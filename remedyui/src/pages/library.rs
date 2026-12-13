//! The library and Your tabs (`src/pages/LibraryPage.tsx`).
//!
//! Routes: `/library`, `/library?item=<id>` (`route.query("item")`) and `/library?mine=1` (`route.query("mine")`).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use guitar_core::Msg;
use guitar_core::data::{LibraryItem, LibraryKind, SkillLevel, library};
use guitar_core::synth_plan::midis_to_pitch_classes;
use guitar_core::tab_edit::apply_score_to_user_tab;
use guitar_core::tab_score::tab_song_to_score;
use guitar_core::theory::{STANDARD_TUNING, ScaleCategory, ScaleDef, get_chord, get_scale, note_to_pc, parse_chord_symbol};
use guitar_core::user_tabs::{
    ExportFile, UserTab, ascii_tab_file, parse_imported_tab_file, user_tab_file, user_tab_midi_file,
    user_tab_to_library_item,
};
use guitar_core::user_tabs_store::PERSIST_ERROR;
use remedy_ui::a11y::{Action, Role, Semantics};
use remedy_ui::core::Insets;
use remedy_ui::host::{FileDialog, ShareFile, ShareOptions};
use remedy_ui::image::{Fit, image};
use remedy_ui::layout::{Align, Justify, Length, Position};
use remedy_ui::reactive::{Signal, untrack};
use remedy_ui::router::Route;
use remedy_ui::style::{ColorRole, Dp, Style};
use remedy_ui::widgets::{self as w, Icon};
use remedy_ui::{El, Ui};

use crate::audio::Owner;
use crate::cx::Cx;
use crate::i18n::Tr;
use crate::pages::practice::{MINT, ROSE, icon_action};
use crate::present;
use crate::shell::hero_picture;
use crate::view::{card, muted, region, small, visible_when};
use crate::widgets::fretboard::{FretboardProps, fretboard};
use crate::widgets::tab_view::{TabViewProps, tab_view};
use crate::widgets::tab_editor::{EditorProps, tab_editor};

const KINDS: [Option<LibraryKind>; 6] = [
    None,
    Some(LibraryKind::Scale),
    Some(LibraryKind::Chord),
    Some(LibraryKind::Riff),
    Some(LibraryKind::Song),
    Some(LibraryKind::Progression),
];
const SKILLS: [Option<SkillLevel>; 4] =
    [None, Some(SkillLevel::Beginner), Some(SkillLevel::Intermediate), Some(SkillLevel::Advanced)];

/// The page's own state, carried over when the page changes its own address (the web's
/// `setSearchParams` keeps the component; this app rebuilds the page on every route).
#[derive(Clone, Default)]
struct Kept {
    q: String,
    kind: Option<LibraryKind>,
    skill: Option<SkillLevel>,
    fav: bool,
    selected: Option<String>,
    msg: Option<String>,
}

thread_local! {
    static KEEP: RefCell<Option<Kept>> = const { RefCell::new(None) };
    /// Chord and progression previews as fretboard scales, made once per distinct set of
    /// tones (the built-in library and Your tabs bound how many there are).
    static PREVIEWS: RefCell<HashMap<(String, Vec<i32>), &'static ScaleDef>> = RefCell::new(HashMap::new());
}

/// One row of the list: a built-in item, or one of Your tabs shown as an item.
#[derive(Clone)]
struct Entry {
    item: LibraryItem,
    /// A user tab's description, to say in the chosen language.
    note: Option<Msg>,
}

impl Entry {
    fn is_user(&self) -> bool {
        self.note.is_some()
    }

    /// `presentLibraryItem`, and the user tab's description in the language.
    fn shown(&self, tr: Tr) -> LibraryItem {
        match &self.note {
            Some(m) => LibraryItem { description: tr.msg(m), genre: Some(tr.tx("User convert")), ..self.item.clone() },
            None => present::library_item(tr, &self.item),
        }
    }
}

const DEGREES: [&str; 12] = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12"];

/// `chordTonesAsScale`: chord tones as a scale the fretboard can show.
fn tones_as_scale(label: String, intervals: &[i32]) -> &'static ScaleDef {
    let mut uniq: Vec<i32> = intervals.iter().map(|i| i.rem_euclid(12)).collect();
    uniq.sort_unstable();
    uniq.dedup();
    PREVIEWS.with(|p| {
        *p.borrow_mut().entry((label.clone(), uniq.clone())).or_insert_with(|| {
            let degrees: &'static [&'static str] = &DEGREES[..uniq.len()];
            Box::leak(Box::new(ScaleDef {
                id: "major",
                name: Box::leak(label.into_boxed_str()),
                intervals: Box::leak(uniq.into_boxed_slice()),
                degrees,
                category: ScaleCategory::Other,
            }))
        })
    })
}

fn root_of(key: Option<&str>) -> i32 {
    let k = key.unwrap_or("");
    let k = k.strip_suffix('m').or_else(|| k.strip_suffix('M')).unwrap_or(k);
    note_to_pc(k).unwrap_or(0)
}

/// `libraryFretboardPreview`: the scale and root a library item shows on the neck.
fn fretboard_preview(item: &LibraryItem) -> Option<(&'static ScaleDef, i32)> {
    let kind = item.kind;
    let some = |s: &Option<String>| s.clone().filter(|v| !v.is_empty());
    if kind == LibraryKind::Scale
        || (some(&item.scale_id).is_some() && kind != LibraryKind::Chord && kind != LibraryKind::Progression)
    {
        let id = some(&item.scale_id).or_else(|| some(&item.theory_id))?;
        return Some((get_scale(&id), root_of(item.key.as_deref())));
    }
    if kind == LibraryKind::Chord {
        let id = some(&item.theory_id).or_else(|| some(&item.scale_id))?;
        let parsed = parse_chord_symbol(&id)?;
        let chord = get_chord(parsed.chord_id);
        let root = note_to_pc(parsed.root)?;
        return Some((tones_as_scale(format!("{}{}", parsed.root, chord.symbol), chord.intervals), root));
    }
    if kind == LibraryKind::Progression {
        let symbols: Vec<String> = match (&item.chords, some(&item.theory_id)) {
            (Some(c), _) if !c.is_empty() => c.clone(),
            (_, Some(t)) => vec![t],
            _ => return None,
        };
        let (mut pcs, mut root) = (Vec::new(), None);
        for sym in &symbols {
            let Some(parsed) = parse_chord_symbol(sym) else { continue };
            let Some(r) = note_to_pc(parsed.root) else { continue };
            let chord = get_chord(parsed.chord_id);
            root.get_or_insert(r);
            for iv in chord.intervals {
                let pc = (r + iv % 12).rem_euclid(12);
                if !pcs.contains(&pc) {
                    pcs.push(pc);
                }
            }
        }
        let root = root?;
        if pcs.is_empty() {
            return None;
        }
        let intervals: Vec<i32> = pcs.iter().map(|pc| (pc - root).rem_euclid(12)).collect();
        return Some((tones_as_scale(symbols.join("–"), &intervals), root));
    }
    None
}

/// `theoryPlayable`: scales, chords and progressions play from theory.
fn theory_playable(e: &Entry) -> bool {
    matches!(e.item.kind, LibraryKind::Scale | LibraryKind::Chord | LibraryKind::Progression)
        || (e.item.scale_id.as_deref().is_some_and(|s| !s.is_empty()) && e.item.tab.is_none() && !e.is_user())
}

/// `searchLibrary`: the filters, then the query against the English text and the shown
/// language's title, description and tab title.
fn search(tr: Tr, q: &str, kind: Option<LibraryKind>, skill: Option<SkillLevel>, only: Option<&[String]>) -> Vec<&'static LibraryItem> {
    let q = q.trim().to_lowercase();
    library()
        .iter()
        .filter(|item| {
            if kind.is_some_and(|k| k != item.kind) || skill.is_some_and(|s| s != item.skill) {
                return false;
            }
            if only.is_some_and(|ids| !ids.contains(&item.id)) {
                return false;
            }
            if q.is_empty() {
                return true;
            }
            let tab_title = item.tab.as_ref().map(|t| t.title.clone()).filter(|t| *t != item.title);
            let localized = [
                present::library_title(tr, item),
                tr.tx_key(&format!("lib.{}.description", item.id), &item.description, &[]),
                tab_title.map(|t| tr.tx_key(&format!("lib.{}.tab", item.id), &t, &[])).unwrap_or_default(),
            ]
            .join(" ");
            let mut hay: Vec<&str> = vec![&item.title, &item.description];
            hay.extend(item.key.as_deref().filter(|s| !s.is_empty()));
            hay.extend(item.genre.as_deref().filter(|s| !s.is_empty()));
            hay.extend(item.tags.iter().map(String::as_str).filter(|s| !s.is_empty()));
            hay.push(&localized);
            hay.join(" ").to_lowercase().contains(&q)
        })
        .collect()
}

/// When a tab was saved, on this device's clock, as the list's description says it
/// (`toLocaleString`).
fn saved_when(cx: &Cx, tab: &UserTab) -> String {
    let offset = cx.ui.local_time().utc_offset;
    match crate::cx::local_stamp(&tab.created_at, offset) {
        Some((day, time)) => format!("{}, {time}", cx.tr.day_stamp(&day)),
        None => tab.created_at.clone(),
    }
}

fn user_entries(cx: &Cx, tabs: &[UserTab]) -> Vec<Entry> {
    tabs.iter()
        .map(|t| {
            let u = user_tab_to_library_item(t, &saved_when(cx, t));
            Entry { item: u.item, note: Some(u.description) }
        })
        .collect()
}

fn user_matches(tr: Tr, e: &Entry, q: &str) -> bool {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let desc = e.note.as_ref().map(|m| tr.msg(m)).unwrap_or_default();
    let mut hay: Vec<&str> = vec![&e.item.title, &desc];
    hay.extend(e.item.key.as_deref());
    hay.extend(e.item.tags.iter().map(String::as_str));
    hay.join(" ").to_lowercase().contains(&q)
}

/// The page's state.
#[derive(Clone)]
struct Lib {
    cx: Cx,
    q: Signal<String>,
    kind: Signal<Option<LibraryKind>>,
    skill: Signal<Option<SkillLevel>>,
    fav: Signal<bool>,
    mine: Signal<bool>,
    selected: Signal<Option<String>>,
    msg: Signal<Option<String>>,
    editing: Signal<bool>,
    playing: Signal<bool>,
    active: Signal<Vec<u8>>,
    tab_stop: Signal<u64>,
    generation: Rc<Cell<u64>>,
    end_timer: Rc<Cell<Option<u64>>>,
}

impl Lib {
    /// The list as filtered now (`items`).
    fn items(&self) -> Vec<Entry> {
        let (tr, s) = (self.cx.tr, self.cx.s);
        let users = s.tabs.with(|t| user_entries(&self.cx, &t.tabs));
        let q = self.q.get();
        if self.mine.get() {
            return users.into_iter().filter(|e| user_matches(tr, e, &q)).collect();
        }
        let (kind, skill, fav) = (self.kind.get(), self.skill.get(), self.fav.get());
        let favorites = s.app.with(|a| a.favorites.clone());
        let builtin = search(tr, &q, kind, skill, fav.then_some(favorites.as_slice()));
        let users: Vec<Entry> = users
            .into_iter()
            .filter(|_| kind.is_none_or(|k| k == LibraryKind::Song))
            .filter(|e| !fav || favorites.contains(&e.item.id))
            .filter(|e| user_matches(tr, e, &q))
            .collect();
        let ids: Vec<String> = users.iter().map(|e| e.item.id.clone()).collect();
        users
            .into_iter()
            .chain(builtin.into_iter().filter(|b| !ids.contains(&b.id)).map(|b| Entry { item: b.clone(), note: None }))
            .collect()
    }

    /// The item shown: the chosen one while it is listed, else the first.
    fn current(&self) -> Option<Entry> {
        let list = self.items();
        let sel = self.selected.get();
        list.iter().find(|e| Some(&e.item.id) == sel.as_ref()).or(list.first()).cloned()
    }

    fn keep(&self) {
        let kept = Kept {
            q: self.q.get_untracked().unwrap_or_default(),
            kind: self.kind.get_untracked().ok().flatten(),
            skill: self.skill.get_untracked().ok().flatten(),
            fav: self.fav.get_untracked().unwrap_or(false),
            selected: self.selected.get_untracked().ok().flatten(),
            msg: self.msg.get_untracked().ok().flatten(),
        };
        KEEP.with(|k| *k.borrow_mut() = Some(kept));
    }

    /// `setSearchParams`: a new address for the same page, its state kept.
    fn go(&self, path: &str) {
        // Pushing the address already shown does nothing, and what was kept would wait for a
        // later, unrelated visit.
        if remedy_ui::router::Route::parse(path) != self.cx.router.route_untracked() {
            self.keep();
        }
        self.cx.go(path);
    }

    fn clear_timer(&self) {
        if let Some(id) = self.end_timer.take() {
            self.cx.ui.cancel_timer(id);
        }
    }

    /// `stopLibraryAudio`: tabs and theory audio stop at once.
    fn stop_audio(&self) {
        self.clear_timer();
        self.generation.set(self.generation.get() + 1);
        let audio = &self.cx.audio;
        audio.stop_all_notes();
        audio.release(Owner::Scale);
        audio.release(Owner::Tabs);
        if self.playing.get_untracked().unwrap_or(false) {
            self.playing.set(false);
        }
        if !self.active.with_untracked(Vec::is_empty).unwrap_or(true) {
            self.active.set(Vec::new());
        }
        // Also on the page's way out, when its signals may already be gone.
        let _ = self.tab_stop.try_update(|n| *n += 1);
    }

    /// `playTheoryItem`.
    fn play(&self, item: &LibraryItem) {
        self.stop_audio();
        self.playing.set(true);
        let audio = self.cx.audio.clone();
        let bpm = self.cx.s.app.with_untracked(|a| a.bpm).unwrap_or(0.0);
        let or = |fallback: f64| if bpm > 0.0 { bpm } else { fallback };
        let generation = self.generation.get();
        let (me, gen_cell) = (self.clone(), self.generation.clone());
        let lit: crate::audio::OnNotes = Some(Rc::new(move |h| {
            if gen_cell.get() == generation {
                me.active.set(midis_to_pitch_classes(&h.midis).into_iter().map(|p| p as u8).collect());
            }
        }));
        let some = |s: &Option<String>| s.clone().filter(|v| !v.is_empty());
        let kind = item.kind;
        let result = if kind == LibraryKind::Scale
            || (some(&item.scale_id).is_some() && kind != LibraryKind::Chord && kind != LibraryKind::Progression)
        {
            some(&item.scale_id).or_else(|| some(&item.theory_id)).map(|id| {
                let k = item.key.clone().unwrap_or_else(|| "C".into());
                let root = k.strip_suffix('m').or_else(|| k.strip_suffix('M')).unwrap_or(&k).to_owned();
                audio.play_scale(&root, &id, 1, false, or(80.0), lit)
            })
        } else if kind == LibraryKind::Chord {
            some(&item.theory_id)
                .or_else(|| some(&item.scale_id))
                .and_then(|id| parse_chord_symbol(&id))
                .map(|p| audio.play_chord(p.root, p.chord_id, false, or(90.0), lit))
        } else if kind == LibraryKind::Progression {
            let symbols: Vec<String> = match (&item.chords, some(&item.theory_id)) {
                (Some(c), _) if !c.is_empty() => c.clone(),
                (_, Some(t)) => t
                    .split(['–', '-', ',', '|', '/'])
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
                    .collect(),
                _ => Vec::new(),
            };
            (!symbols.is_empty()).then(|| audio.play_progression(&symbols, or(80.0), 2.0, lit))
        } else {
            None
        };
        let seconds = match result {
            Some(Ok(s)) => s,
            Some(Err(e)) => {
                self.playing.set(false);
                self.active.set(Vec::new());
                audio.release(Owner::Scale);
                self.msg.set(Some(self.cx.tr.tx(&e)));
                return;
            }
            None => {
                self.playing.set(false);
                return;
            }
        };
        // The phrase's end clears the player (a stop or a switch moves the generation on).
        let start = audio.generation();
        let me = self.clone();
        let wait = Duration::from_secs_f64((seconds + 0.12).max(0.2));
        let id = self.cx.ui.after(wait, move || {
            me.end_timer.set(None);
            if me.cx.audio.generation() != start {
                return;
            }
            me.cx.audio.stop_all_notes();
            me.cx.audio.release(Owner::Scale);
            me.playing.set(false);
            me.active.set(Vec::new());
        });
        self.end_timer.set(Some(id));
    }

    /// `importGrtab`.
    fn import(&self, path: &std::path::Path) {
        let tr = self.cx.tr;
        self.msg.set(None);
        let Ok(text) = std::fs::read_to_string(path) else {
            self.msg.set(Some(tr.tx("Could not read that file.")));
            return;
        };
        let now = self.cx.iso_now();
        let Some(tab) = parse_imported_tab_file(&text, &now) else {
            self.msg.set(Some(tr.tx("Not a valid .grtab.json file.")));
            return;
        };
        // A file whose id is already here comes in beside that tab, not over it.
        let taken = self.cx.s.tabs.with_untracked(|t| t.tabs.iter().any(|x| x.id == tab.id)).unwrap_or(false);
        let id = if tab.id.starts_with("user-") && !taken {
            tab.id.clone()
        } else {
            format!("user-import-{}", radix36(self.cx.now_ms() as u64))
        };
        let mut tags = tab.tags.clone();
        for t in ["imported", "user"] {
            if !tags.iter().any(|x| x == t) {
                tags.push(t.to_owned());
            }
        }
        let created = if tab.created_at.is_empty() { now.clone() } else { tab.created_at.clone() };
        let imported = UserTab { id: id.clone(), updated_at: now.clone(), created_at: created, tags, ..tab };
        let title = imported.title.clone();
        self.cx.s.tabs.update(|t| t.upsert_tab(imported, &now));
        self.selected.set(Some(id));
        self.msg.set(Some(tr.fx("Imported \"{title}\" into Your tabs.", &[("title", title)])));
        self.go("/library?mine=1");
    }

    /// Saves an export where the person chooses (a save dialog, or the share sheet where
    /// there is no dialog).
    fn export(&self, file: ExportFile, filter: &str) {
        let (app, msg) = (self.cx.app.clone(), self.msg);
        let mut dialog = FileDialog::default();
        dialog.save = true;
        dialog.file_name = Some(file.name.clone());
        let ext = file.name.rsplit('.').next().unwrap_or("").to_owned();
        dialog.filters = vec![(filter.to_owned(), vec![ext])];
        let shared = file.clone();
        app.clone().try_file_dialog(None, dialog, move |chosen| match chosen {
            Ok(paths) => {
                if let Some(path) = paths.first()
                    && let Err(e) = std::fs::write(path, &file.bytes)
                {
                    msg.set(Some(e.to_string()));
                }
            }
            Err(_) => {
                let share = ShareOptions::new()
                    .title(shared.name.clone())
                    .file(ShareFile::new(shared.name, shared.mime, shared.bytes));
                app.share(None, share, |_| {});
            }
        });
    }
}

fn radix36(mut n: u64) -> String {
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    loop {
        out.push(DIGITS[(n % 36) as usize]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// A filter button: mint text while it is on (`btn-ghost text-xs`, `text-mint`).
fn filter(ui: &Ui, label: String, on: impl Fn() -> bool + 'static, press: impl Fn() + 'static) -> El {
    let on = Rc::new(on);
    let (o1, o2, name) = (on.clone(), on, label.clone());
    let el = w::button(ui, label, press)
        .style(move || if o1() { Style::new().foreground(MINT) } else { Style::new() })
        .semantics(move || Semantics::new(Role::Button).label(name.clone()).checked(o2()).action(Action::Click));
    // The web marks the current filter by its mint text alone, not a filled button.
    el
}

/// The page.
pub fn build(cx: &Cx, route: &Route) -> El {
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;
    let mine_param = route.query("mine").as_deref() == Some("1");
    let item_param = route.query("item").or_else(|| route.query("id"));
    let kept = KEEP.with(|k| k.borrow_mut().take()).unwrap_or_default();
    let active_tab = s.tabs.with_untracked(|t| t.active_tab_id.clone()).ok().flatten();
    let first = library().first().map(|i| i.id.clone());
    let lib = Lib {
        cx: cx.clone(),
        q: Signal::new(kept.q),
        kind: Signal::new(kept.kind),
        skill: Signal::new(kept.skill),
        fav: Signal::new(kept.fav),
        mine: Signal::new(mine_param),
        selected: Signal::new(kept.selected.or_else(|| item_param.clone()).or(active_tab).or(first)),
        msg: Signal::new(kept.msg),
        editing: Signal::new(false),
        playing: Signal::new(false),
        active: Signal::new(Vec::new()),
        tab_stop: Signal::new(0),
        generation: Rc::default(),
        end_timer: Rc::default(),
    };
    // A deep link to an item: built-in ones show among the built-ins, Your tabs among yours.
    if let Some(id) = &item_param {
        let builtin = library().iter().any(|i| &i.id == id);
        let user = s.tabs.with_untracked(|t| t.get(id).is_some()).unwrap_or(false);
        if builtin || user {
            lib.selected.set(Some(id.clone()));
            let mine = id.starts_with("user-") || user;
            lib.mine.set(mine);
            let active = mine.then(|| id.clone());
            s.tabs.update(|t| t.active_tab_id = active);
        }
    }

    // The header.
    let saved = move || s.tabs.with(|t| t.tabs.len());
    let l1 = lib.clone();
    let import = icon_action(ui, || Icon::Upload, move || tr.tx("Import .grtab"), || false, move || {
        let mut dialog = FileDialog::default();
        dialog.filters = vec![(tr.tx("Import .grtab"), vec!["json".to_owned()])];
        let l = l1.clone();
        l1.cx.app.file_dialog(None, dialog, move |paths| {
            // The page may have gone while the dialog was open.
            if let Some(p) = paths.first()
                && l.msg.get_untracked().is_ok()
            {
                l.import(p);
            }
        });
    });
    let c = cx.clone();
    let convert = icon_action(ui, || Icon::Upload, move || tr.tx("Convert song"), || true, move || c.go("/upload"));
    let picture = image(ui, hero_picture(), "", Fit::Cover).style(Style::new().opacity(0.25)).layout(|l| {
        l.position = Position::Absolute;
        l.inset = Insets::all(0.0);
        l.width = Length::Percent(1.0);
        l.height = Length::Percent(1.0);
    });
    let words = w::wrap(ui)
        .gap(u * 3.0)
        .fill_width()
        .justify(Justify::SpaceBetween)
        .align(Align::Start)
        .padding(Insets::all(u * 5.0))
        .child(
            w::column(ui)
                .gap(u)
                .layout(|l| l.min_width = Length::Px(0.0))
                .child(super::title(cx, tr.tx("Library")))
                .child(muted(ui, move || {
                    tr.fx(
                        "{saved} saved converts · {open} open items (public domain / traditional / original).",
                        &[("saved", saved().to_string()), ("open", library().len().to_string())],
                    )
                })),
        )
        .child(w::wrap(ui).gap(u * 2.0).child(import).child(convert));
    let header = w::card(ui).padding(Insets::all(0.0)).clip().fill_width().child(picture).child(words);

    // The save failure or the last message.
    let msg = lib.msg;
    let persist = move || s.tabs.with(|t| t.persist_error.is_some());
    let alert = visible_when(
        w::text(ui, move || {
            if s.tabs.with(|t| t.persist_error) == Some(PERSIST_ERROR) { tr.tx(PERSIST_ERROR) } else { String::new() }
        })
        .padding(Insets::symmetric(u * 2.0, u * 3.0))
        .fill_width()
        .style(Style::new().foreground(ROSE).background(ROSE.with_alpha(0.1)).border(ROSE.with_alpha(0.25)).radius(Dp::Px(12.0)))
        .semantics(move || Semantics::new(Role::Alert).label(tr.tx(PERSIST_ERROR))),
        persist,
    );
    let note = visible_when(
        w::text(ui, move || msg.get().unwrap_or_default()).style(Style::new().foreground(MINT)).padding(Insets::symmetric(0.0, u)),
        move || !persist() && msg.with(Option::is_some),
    );

    // The list and its filters.
    // The engine's search box, built here so it can start on the kept query.
    let field = ui
        .text_field("text_input", remedy_ui::view::FieldKind::Single)
        .purpose(remedy_ui::view::InputPurpose::Search)
        .label(tr.tx("Search library"))
        .placeholder(tr.tx("Search library"));
    field.set_value(&lib.q.get_untracked().unwrap_or_default());
    let _ = field.el().variant("bare");
    let (f2, q) = (field.clone(), lib.q);
    let field = field.on_change(move || q.set(f2.value()));
    let search_box = ui
        .el("search")
        .row()
        .align(Align::Center)
        .gap(u * 1.5)
        .fill_width()
        .child(w::icon(ui, Icon::Search, ui.theme().type_scale.body + 2.0))
        .child(field.el().grow(1.0));
    let (l2, l3, fav) = (lib.clone(), lib.clone(), lib.fav);
    let (m1, m2) = (lib.mine, lib.mine);
    let sources = w::wrap(ui)
        .gap(u * 1.5)
        .child(filter(ui, tr.tx("Your tabs"), move || m1.get(), move || {
            l2.mine.set(true);
            l2.go("/library?mine=1");
        }))
        .child(filter(ui, tr.tx("Built-in"), move || !m2.get(), move || {
            l3.mine.set(false);
            l3.go("/library");
        }))
        .child(filter(ui, tr.tx("Favorites"), move || fav.get(), move || fav.update(|f| *f = !*f)));
    let kind = lib.kind;
    let kinds = KINDS.iter().fold(w::wrap(ui).gap(u), |row, k| {
        let k = *k;
        let label = k.map_or_else(|| tr.tx("All"), |k| present::kind_label(tr, k));
        row.child(filter(ui, label, move || kind.get() == k, move || kind.set(k)))
    });
    let skill = lib.skill;
    let skills = SKILLS.iter().fold(w::wrap(ui).gap(u), |row, k| {
        let k = *k;
        let label = k.map_or_else(|| tr.tx("All"), |k| present::skill_label(tr, k));
        row.child(filter(ui, label, move || skill.get() == k, move || skill.set(k)))
    });
    let mine = lib.mine;
    let built_in_filters =
        visible_when(w::column(ui).gap(u * 2.0).fill_width().child(kinds).child(skills), move || !mine.get());

    let l4 = lib.clone();
    let list_key = move || {
        let favorites = s.app.with(|a| a.favorites.clone());
        let current = l4.current().map(|e| e.item.id);
        let ids: Vec<(String, bool, bool)> = l4
            .items()
            .into_iter()
            .map(|e| {
                let fav = favorites.contains(&e.item.id);
                let on = current.as_ref() == Some(&e.item.id);
                (e.item.id, fav, on)
            })
            .collect();
        (ids, tr.index())
    };
    let l5 = lib.clone();
    let rows = region(ui, list_key, move |(ids, _)| {
        let (ui, tr) = (&l5.cx.ui, l5.cx.tr);
        let entries = untrack(|| l5.items());
        if ids.is_empty() {
            return w::column(ui).padding(Insets::symmetric(u * 6.0, u * 2.0)).align(Align::Center).fill_width().child(muted(ui, tr.tx("No matches.")));
        }
        ids.iter().fold(w::column(ui).gap(u).fill_width(), |col, (id, fav, on)| {
            let Some(e) = entries.iter().find(|e| &e.item.id == id) else { return col };
            let item = e.shown(tr);
            let kind = present::kind_label(tr, item.kind);
            let skill = present::skill_label(tr, item.skill);
            let meta = match item.key.as_deref().filter(|k| !k.is_empty()) {
                Some(k) => tr.fx("{kind} · {skill} · {key}", &[("kind", kind), ("skill", skill), ("key", k.to_owned())]),
                None => tr.fx("{kind} · {skill}", &[("kind", kind), ("skill", skill)]),
            };
            let (l, pick_id) = (l5.clone(), id.clone());
            let title = item.title.clone();
            let pick = ui
                .el("button")
                .variant("quiet")
                .column()
                .gap(u * 0.5)
                .align(Align::Start)
                .grow(1.0)
                .layout(|l| l.min_width = Length::Px(0.0))
                .padding(Insets::symmetric(u * 2.5, u * 3.0))
                .child(w::text(ui, item.title.clone()).style(Style::new().weight(500.0)))
                .child(small(ui, meta.clone()))
                .on_click(move || {
                    l.selected.set(Some(pick_id.clone()));
                    let user = pick_id.starts_with("user-").then(|| pick_id.clone());
                    l.cx.s.tabs.update(|t| t.active_tab_id = user);
                    l.editing.set(false);
                })
                .semantics(
                    Semantics::new(Role::Button).label(title.clone()).description(meta).checked(*on).action(Action::Click),
                );
            let fav_id = id.clone();
            let fav_label = if *fav {
                tr.fx("Remove {title} from favorites", &[("title", title.clone())])
            } else {
                tr.fx("Add {title} to favorites", &[("title", title.clone())])
            };
            let heart = w::icon_button(ui, Icon::Star, fav_label.clone(), move || {
                s.app.update(|a| a.toggle_favorite(&fav_id))
            })
            .style(Style::new().foreground(if *fav { ColorRole::Accent } else { ColorRole::Muted }))
            .semantics(Semantics::new(Role::Button).label(fav_label).checked(*fav).action(Action::Click));
            let row = w::row(ui)
                .align(Align::Center)
                .fill_width()
                .child(pick)
                .child(heart)
                .style(if *on {
                    Style::new().border(MINT.with_alpha(0.4)).background(MINT.with_alpha(0.1)).radius(Dp::Px(12.0))
                } else {
                    Style::new().border(ColorRole::Line).background(ColorRole::Card).radius(Dp::Px(12.0))
                });
            col.child(row)
        })
    });
    let list = w::scroll(ui).fill_width().child(rows);
    let (target, wui) = (list.clone(), ui.clone());
    let list = list.bind(move || {
        let h = wui.window_size().height * 0.6;
        let _ = target.clone().layout(move |l| {
            l.max_height = Length::Px(h);
            l.grow = 0.0;
        });
    });
    let aside = w::column(ui)
        .gap(u * 3.0)
        .fill_width()
        .child(search_box)
        .child(sources)
        .child(built_in_filters)
        .child(list);
    // 384 px beside the item on a wide window (`lg:w-96`), the full width above it otherwise.
    let (target, wui) = (aside.clone(), ui.clone());
    let aside = aside.bind(move || {
        let wide = wui.window_size().width >= 1024.0;
        let _ = target.clone().layout(move |l| {
            l.width = if wide { Length::Px(384.0) } else { Length::Percent(1.0) };
            l.shrink = 0.0;
        });
    });

    // The item shown.
    let l6 = lib.clone();
    let detail_key = move || {
        let e = l6.current();
        let user = e.as_ref().filter(|e| e.is_user()).and_then(|e| s.tabs.with(|t| t.get(&e.item.id).map(|t| t.updated_at.clone())));
        (e.map(|e| e.item.id), user, l6.editing.get(), l6.mine.get(), tr.index())
    };
    let l7 = lib.clone();
    let detail = region(ui, detail_key, move |(id, _, editing, mine, _)| {
        let entry = untrack(|| l7.current());
        detail(&l7, entry.filter(|e| Some(&e.item.id) == id.as_ref()), *editing, *mine)
    });

    let body = w::column(ui).gap(u * 5.0).fill_width().child(aside).child(detail.grow(1.0));
    let (b, wui) = (body.clone(), ui.clone());
    let body = body.bind(move || {
        let wide = wui.window_size().width >= 1024.0;
        let b = if wide { b.clone().row() } else { b.clone().column() };
        let _ = b.align(Align::Start);
    });

    // Switching items stops what plays (the editor holds its own unsaved work).
    let (l8, seen) = (lib.clone(), Cell::new(false));
    let page = w::column(ui).gap(u * 6.0).fill_width().child(header).child(alert).child(note).child(body);
    let page = page.bind(move || {
        let _ = l8.current().map(|e| e.item.id);
        if seen.replace(true) {
            untrack(|| l8.stop_audio());
        }
    });
    // Your tabs' active tab (a fresh import or save) becomes the item shown.
    let sel = lib.selected;
    let page = page.bind(move || {
        if let Some(id) = s.tabs.with(|t| t.active_tab_id.clone()) {
            untrack(|| {
                if sel.with_untracked(|cur| cur.as_ref() != Some(&id)).unwrap_or(true) {
                    sel.set(Some(id));
                }
            });
        }
    });
    page.on_removed(move || lib.stop_audio())
}

/// The shown item's card, preview and player.
fn detail(lib: &Lib, entry: Option<Entry>, editing: bool, mine: bool) -> El {
    let (cx, ui, tr, s) = (&lib.cx, &lib.cx.ui, lib.cx.tr, lib.cx.s);
    let u = ui.theme().spacing.unit;
    let Some(entry) = entry else {
        let c = cx.clone();
        let mut empty = card(ui)
            .padding(Insets::all(u * 8.0))
            .align(Align::Center)
            .child(muted(ui, if mine { tr.tx("No saved converts yet.") } else { tr.tx("Select an item") }));
        if mine {
            empty = empty.child(icon_action(ui, || Icon::Upload, move || tr.tx("Drop an MP3 to convert"), || true, move || {
                c.go("/upload")
            }));
        }
        return empty;
    };
    let shown = entry.shown(tr);
    let user = if entry.is_user() { s.tabs.with_untracked(|t| t.get(&entry.item.id).cloned()).ok().flatten() } else { None };
    let playable = theory_playable(&entry);

    let mut actions = w::wrap(ui).gap(u * 2.0);
    if playable {
        let (l, item, playing) = (lib.clone(), entry.item.clone(), lib.playing);
        let b = icon_action(
            ui,
            move || if playing.get() { Icon::Stop } else { Icon::Play },
            move || if playing.get() { tr.tx("Stop") } else { tr.tx("Play") },
            || true,
            move || {
                if l.playing.get_untracked().unwrap_or(false) {
                    l.stop_audio();
                } else {
                    l.play(&item);
                }
            },
        )
        .semantics(move || {
            Semantics::new(Role::Button)
                .label(if playing.get() { tr.tx("Stop playback") } else { tr.tx("Play") })
                .action(Action::Click)
        });
        actions = actions.child(b);
    }
    if let Some(tab) = &user {
        let editing_sig = lib.editing;
        actions = actions.child(icon_action(
            ui,
            || Icon::Note,
            move || if editing_sig.get() { tr.tx("Close editor") } else { tr.tx("Edit tab") },
            || false,
            move || editing_sig.update(|e| *e = !*e),
        ));
        let (l, t) = (lib.clone(), tab.clone());
        actions = actions.child(icon_action(ui, || Icon::Download, move || tr.tx(".grtab"), || false, move || {
            l.export(user_tab_file(&t, None, &l.cx.iso_now()), ".grtab.json")
        }));
        let (l, t) = (lib.clone(), tab.clone());
        actions = actions.child(w::button(ui, tr.tx("ASCII"), move || {
            l.export(ascii_tab_file(&t, None, |m| l.cx.tr.msg(m)), "ASCII tab")
        }));
        let (l, t) = (lib.clone(), tab.clone());
        let midi = w::button(ui, tr.tx("MIDI"), move || l.export(user_tab_midi_file(&t, None), "MIDI"));
        w::tooltip(&midi, tr.tx("MIDI with embedded tempo (rebuilds from score if needed)"));
        actions = actions.child(midi);
        let (l, id) = (lib.clone(), tab.id.clone());
        let armed = Signal::new(false);
        let armed2 = armed;
        actions = actions.child(
            icon_action(
                ui,
                || Icon::Trash,
                move || if armed.get() { tr.tx("Press again to delete") } else { tr.tx("Delete") },
                || false,
                move || {
                    // The first press arms it: a tab is not gone on one slip of the finger.
                    if !armed2.get_untracked().unwrap_or(false) {
                        return armed2.set(true);
                    }
                    l.cx.s.tabs.update(|t| t.remove_tab(&id));
                    l.selected.set(None);
                    l.msg.set(Some(l.cx.tr.tx("Removed from Your tabs.")));
                },
            )
            .style(Style::new().foreground(ColorRole::Danger)),
        );
    }
    let top = card(ui)
        .padding(Insets::all(u * 4.0))
        .child(
            w::wrap(ui)
                .gap(u * 3.0)
                .fill_width()
                .justify(Justify::SpaceBetween)
                .align(Align::Start)
                .child(
                    w::column(ui)
                        .gap(u)
                        .layout(|l| l.min_width = Length::Px(0.0))
                        .child(w::heading(ui, 2, shown.title.clone()))
                        .child(muted(ui, shown.description.clone())),
                )
                .child(actions),
        );

    let mut out = w::column(ui).gap(u * 4.0).fill_width().child(top);
    if let Some((scale, root)) = fretboard_preview(&entry.item) {
        let mut p = FretboardProps::new(scale, root);
        p.show_degrees = s.app.with_untracked(|a| a.show_degrees).unwrap_or(true);
        p.active_pcs = lib.active;
        p.dim_inactive_while_playing = true;
        out = out.child(fretboard(cx, p));
    }
    let stop_token = Some(lib.tab_stop);
    if let (true, Some(tab)) = (editing, &user) {
        let (l, t) = (lib.clone(), tab.clone());
        let save = Rc::new(move |score: guitar_core::score::TabScore| {
            let now = l.cx.iso_now();
            let next = apply_score_to_user_tab(&t, &score, &now);
            let title = next.title.clone();
            l.cx.s.tabs.update(|s| s.upsert_tab(next, &now));
            l.editing.set(false);
            l.msg.set(Some(l.cx.tr.fx("Saved edits · \"{title}\"", &[("title", title)])));
        });
        let editing_sig = lib.editing;
        let tuning = tab.tab.tuning.as_ref().filter(|t| t.len() == 6).map_or(STANDARD_TUNING, |t| std::array::from_fn(|i| t[i]));
        let props = EditorProps {
            score: tab.score.clone(),
            title: tab.title.clone(),
            tuning,
            source: None,
            on_save: save,
            on_cancel: Rc::new(move || editing_sig.set(false)),
        };
        out = out.child(tab_editor(cx, props));
    } else if let Some(tab) = user.as_ref().filter(|t| !t.score.notes.is_empty()) {
        out = out.child(tab_view(cx, &tab.score, TabViewProps { title: Some(tab.title.clone()), stop_token, ..Default::default() }));
    } else if let (Some(song), Some(shown_tab)) = (&entry.item.tab, &shown.tab) {
        let tuning = s.app.with_untracked(|a| a.tuning()).unwrap_or(STANDARD_TUNING);
        let score = tab_song_to_score(song, &tuning);
        out = out.child(tab_view(cx, &score, TabViewProps { title: Some(shown_tab.title.clone()), stop_token, ..Default::default() }));
        // The lessons and the ear are written for standard tuning.
        if tuning == STANDARD_TUNING
            && let Some(listen) = crate::widgets::listen::for_tab(cx, &entry.item.id)
        {
            out = out.child(listen);
        }
    } else if playable {
        let what = match entry.item.kind {
            LibraryKind::Progression => tr.tx("to hear this progression."),
            LibraryKind::Chord => tr.tx("to hear this chord."),
            _ => tr.tx("to hear this scale."),
        };
        out = out.child(
            w::wrap(ui)
                .gap(u)
                .padding(Insets::symmetric(0.0, u))
                .child(small(ui, tr.tx("Use")))
                .child(w::text(ui, tr.tx("Play")).style(Style::new().foreground(MINT).text_size(Dp::Px(12.0))))
                .child(small(ui, what))
                .child(small(ui, tr.tx("Switching items stops audio automatically."))),
        );
    }
    out
}
