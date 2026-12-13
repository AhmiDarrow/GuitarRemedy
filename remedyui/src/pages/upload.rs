//! Song → tabs (`src/pages/UploadPage.tsx`): an audio, MIDI, MusicXML, Guitar Pro or
//! `.grtab.json` file becomes a fretted tab with its key, an explanation and a practice plan,
//! saved to Your tabs, editable (`components/TabEditor.tsx`, in [`editor`]) and exportable.
//!
//! Routes: `/upload`.
//!
//! Conversion runs off the UI thread with its progress on the page and a Cancel button;
//! while it runs the page holds `"conversion"`, and the editor holds `"unsaved-tab"` while
//! its draft has changes, so an update never restarts the app over either.
//!
//! Two routes the shipped page advertised but never took are added here: `.mxl` (a
//! compressed MusicXML score, through the core's `parse_mxl`) and `.grtab.json` (a Your tabs
//! export). The shipped app showed "Unknown format" for both.


use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use guitar_core::Msg;
use guitar_core::audio_to_midi::{
    ConvertOpts, PcmToMidiOpts, StemDraftOpts, StemKind, SwingFeel, VoiceMode, convert_stem_drafts,
};
use guitar_core::breakdown::{
    AUDIO_EXTENSIONS, AUDIO_FORMATS_LABEL, ConvertStage, DecodedAudio, ImportSettings, MidiTabsExtra,
    breakdown_file, is_audio_upload, midi_bytes_to_guitar_tabs, music_xml_to_breakdown,
};
use guitar_core::musicxml::parse_mxl;
use guitar_core::score::{ImportKind, RemedyBreakdown, TabScore};
use guitar_core::tab_edit::apply_score_to_breakdown;
use guitar_core::theory::{FretPositionPrefer, get_scale, note_to_pc};
use guitar_core::user_tabs::{
    ExportFile, UserTab, ascii_tab_file, parse_imported_tab_file, user_tab_file, user_tab_midi_file,
    user_tab_to_midi_bytes,
};
use remedy_ui::core::Insets;
use remedy_ui::host::{DropEffect, FileDialog};
use remedy_ui::image::{Fit, Source, image};
use remedy_ui::layout::{Align, Length};
use remedy_ui::reactive::Signal;
use remedy_ui::router::Route;
use remedy_ui::style::{BorderStyle, ColorRole, Gradient, Style};
use remedy_ui::view::{RichText, TextStylePatch};
use remedy_ui::widgets::{self as w, Icon};
use remedy_ui::{BackgroundJob, El, Ui};

use crate::cx::Cx;
use crate::view::{card, choice, eyebrow, flex_cell, muted, region, small, visible_when, whole_number};
use crate::widgets::fretboard::{FretboardProps, fretboard};
use crate::widgets::tab_editor as editor;
use crate::widgets::tab_view::{TabViewProps, tab_view};

/// The picture behind the heading (`public/assets/practice-grove.png`).
fn grove_picture() -> Source {
    static BYTES: OnceLock<Arc<[u8]>> = OnceLock::new();
    Source::Bytes(
        BYTES
            .get_or_init(|| Arc::from(&include_bytes!("../../../public/assets/practice-grove.png")[..]))
            .clone(),
    )
}

const STEMS: [StemKind; 4] = [StemKind::Auto, StemKind::Lead, StemKind::Harmonic, StemKind::Mix];
const VOICES: [VoiceMode; 3] = [VoiceMode::Auto, VoiceMode::Mono, VoiceMode::Multi];
const SWINGS: [SwingFeel; 3] = [SwingFeel::None, SwingFeel::Light, SwingFeel::Medium];
const POSITIONS: [FretPositionPrefer; 3] = [FretPositionPrefer::Auto, FretPositionPrefer::Open, FretPositionPrefer::Mid];
/// The structured sources the open dialog offers besides audio (`desktop.ts`, with `.mxl`).
const TAB_EXTENSIONS: [&str; 14] =
    ["mid", "midi", "xml", "musicxml", "mxl", "gp", "gp3", "gp4", "gp5", "gpx", "gp7", "gpif", "grtab", "json"];

/// One stem's draft in "Per-stem drafts (compare)".
#[derive(Clone, Debug, PartialEq)]
struct StemRow {
    stem: &'static str,
    score: f64,
    notes: usize,
}

/// The page's state. Every field is a signal, so it is `Copy` into closures and threads.
#[derive(Clone, Copy)]
struct Page {
    breakdown: Signal<Option<RemedyBreakdown>>,
    /// Bumped whenever `breakdown` is replaced: the results are rebuilt from it.
    version: Signal<u64>,
    saved: Signal<Option<UserTab>>,
    busy: Signal<bool>,
    status: Signal<Option<Msg>>,
    stage: Signal<Option<ConvertStage>>,
    error: Signal<Option<Msg>>,
    editing: Signal<bool>,
    tempo: Signal<f64>,
    trim: Signal<f64>,
    stem: Signal<usize>,
    voices: Signal<usize>,
    swing: Signal<usize>,
    position: Signal<usize>,
    drafts: Signal<Vec<StemRow>>,
    /// 0–1 while a conversion runs.
    progress: Signal<Option<f32>>,
    /// The conversion under way; progress from an older (cancelled) one is ignored.
    run: Signal<u64>,
}

/// An uploaded recording: its name and bytes.
type Recording = (String, Arc<[u8]>);

/// The page with what does not fit in a signal: the uploaded recording and the job.
#[derive(Clone)]
struct Upload {
    cx: Cx,
    p: Page,
    source: Rc<RefCell<Option<Recording>>>,
    job: Rc<RefCell<Option<BackgroundJob>>>,
    removed: Rc<Cell<bool>>,
}

/// What the conversion thread hands back.
struct Converted {
    name: String,
    result: Result<RemedyBreakdown, Msg>,
    drafts: Vec<StemRow>,
    /// A `.grtab.json` upload keeps its tab's id.
    replace: Option<String>,
}

/// The page.
pub fn build(cx: &Cx, _route: &Route) -> El {
    let ui = &cx.ui;
    let u = ui.theme().spacing.unit;
    let p = Page {
        breakdown: Signal::new(None),
        version: Signal::new(0),
        saved: Signal::new(None),
        busy: Signal::new(false),
        status: Signal::new(None),
        stage: Signal::new(None),
        error: Signal::new(None),
        editing: Signal::new(false),
        tempo: Signal::new(0.0),
        trim: Signal::new(90.0),
        stem: Signal::new(0),
        voices: Signal::new(0),
        swing: Signal::new(0),
        position: Signal::new(0),
        drafts: Signal::new(Vec::new()),
        progress: Signal::new(None),
        run: Signal::new(0),
    };
    let up = Upload { cx: cx.clone(), p, source: Rc::default(), job: Rc::default(), removed: Rc::default() };

    let errors = {
        let tr = cx.tr;
        visible_when(
            w::card(ui)
                .padding(Insets::all(u * 4.0))
                .fill_width()
                .style(Style::new().border(ColorRole::Danger))
                .child(
                    w::row(ui)
                        .gap(u * 2.0)
                        .align(Align::Start)
                        .child(w::icon(ui, Icon::Alert, ui.theme().type_scale.body))
                        .child(
                            w::text(ui, move || p.error.get().map(|m| tr.msg(&m)).unwrap_or_default())
                                .style(Style::new().foreground(ColorRole::Danger))
                                .grow(1.0),
                        ),
                )
                .semantics(move || {
                    let text = p.error.get().map(|m| tr.msg(&m)).unwrap_or_default();
                    remedy_ui::a11y::Semantics::new(remedy_ui::a11y::Role::Alert).label(text)
                }),
            move || p.error.with(Option::is_some),
        )
    };

    // Rebuilt whole when the result changes or the editor opens or closes.
    let results = region(ui, move || (p.version.get(), p.editing.get()), {
        let up = up.clone();
        move |&(_, editing)| match up.p.breakdown.get_untracked().ok().flatten() {
            Some(b) => results(&up, &b, editing),
            None => w::column(&up.cx.ui),
        }
    });

    let up2 = up.clone();
    w::column(ui)
        .gap(u * 6.0)
        .fill_width()
        .child(hero(cx))
        .child(pipeline(&up))
        .child(drop_zone(&up))
        .child(errors)
        .child(results)
        .on_removed(move || {
            // A page left mid-import stops it and lets updates go.
            up2.removed.set(true);
            if let Some(job) = up2.job.borrow_mut().take() {
                job.cancel();
            }
            up2.cx.hold("conversion", false);
        })
}

// ---- small pieces ------------------------------------------------------------------------

/// A label of rich text (bold and coloured runs in one paragraph).
pub(crate) fn rich_label(ui: &Ui, text: RichText) -> El {
    ui.el("label").text(text).fill_width()
}

/// The monospace run of a sentence (`font-mono`).
pub(crate) fn mono(ui: &Ui) -> TextStylePatch {
    let mut p = TextStylePatch::default();
    p.families = Some(ui.theme().mono_families.clone());
    p
}

/// A run with an optional weight and colour.
pub(crate) fn run(weight: Option<f32>, color: Option<remedy_ui::core::Color>) -> TextStylePatch {
    let mut p = TextStylePatch::default();
    p.weight = weight;
    p.color = color;
    p
}

/// A bold run in the accent colour (`<strong className="text-mint">`).
pub(crate) fn strong_accent(ui: &Ui) -> TextStylePatch {
    run(Some(600.0), Some(ui.theme().colors.accent))
}

/// A bold run in the text colour (`<strong className="text-[var(--text)]">`).
fn strong(ui: &Ui) -> TextStylePatch {
    run(Some(600.0), Some(ui.theme().colors.text))
}

/// A run in the text colour inside muted text (`<span className="text-[var(--text)]">`).
fn plain(ui: &Ui) -> TextStylePatch {
    run(None, Some(ui.theme().colors.text))
}

fn accent(ui: &Ui) -> TextStylePatch {
    run(None, Some(ui.theme().colors.accent))
}

/// A button with an icon before its label (the web's lucide icon + text buttons).
pub(crate) fn icon_button_with_label(
    ui: &Ui,
    glyph: Icon,
    label: String,
    on_press: impl Fn() + 'static,
) -> El {
    use remedy_ui::a11y::{Action, Role, Semantics};
    let u = ui.theme().spacing.unit;
    ui.el("button")
        .row()
        .align(Align::Center)
        .justify(remedy_ui::layout::Justify::Center)
        .gap(u * 1.5)
        .child(w::icon(ui, glyph, ui.theme().type_scale.small + 2.0))
        .child(ui.el("button_label").text(RichText::plain(label.clone())).nowrap())
        .on_click(on_press)
        .semantics(Semantics::new(Role::Button).label(label).action(Action::Click))
}

/// `left` and `right` side by side on a wide window (`right` fixed at `right_width`), one
/// over the other on a narrow one (`lg:grid-cols-[minmax(0,1fr)_<w>px]`).
pub(crate) fn two_columns(ui: &Ui, left: El, right: El, right_width: f32) -> El {
    let u = ui.theme().spacing.unit;
    let holder = w::row(ui).gap(u * 4.0).fill_width().align(Align::Start);
    let (h, l, r, ui2) = (holder.clone(), left.clone(), right.clone(), ui.clone());
    holder.child(left.grow(1.0).layout(|l| l.min_width = Length::Px(0.0))).child(right).bind(move || {
        let wide = ui2.window_size().width >= 1024.0;
        let _ = h.clone().layout(move |x| {
            x.axis = if wide { remedy_ui::layout::Axis::Row } else { remedy_ui::layout::Axis::Column };
        });
        let _ = r.clone().layout(move |x| {
            x.width = if wide { Length::Px(right_width) } else { Length::Percent(1.0) };
            x.shrink = 0.0;
        });
        let _ = l.clone().layout(move |x| x.width = if wide { Length::Auto } else { Length::Percent(1.0) });
    })
}

/// `[^\w\-]+` → `_`, at most 48 characters (the MIDI download's name).
fn file_base(title: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in title.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            out.push(c);
            gap = false;
        } else if !gap {
            out.push('_');
            gap = true;
        }
    }
    out.chars().take(48).collect()
}

/// The score a breakdown shows (`toScore`).
fn to_score(b: &RemedyBreakdown) -> TabScore {
    if !b.score.notes.is_empty() {
        return b.score.clone();
    }
    TabScore {
        title: Some(b.title.clone()),
        tempo: Some(b.tempo_bpm),
        key: Some(format!("{} {}", b.key.root, b.key.scale_name)),
        strings: Some(6),
        notes: b.tab_notes.clone(),
        ..TabScore::default()
    }
}

// ---- the heading and the converter's settings ---------------------------------------------

fn hero(cx: &Cx) -> El {
    let (ui, tr) = (&cx.ui, cx.tr);
    let u = ui.theme().spacing.unit;
    let text = RichText::new()
        .text(&tr.tx("Drop an "))
        .styled(&tr.tx("MP3 / WAV"), strong_accent(ui))
        .text(&tr.tx(" and Remedy runs a clean three-step converter: "))
        .styled(&tr.tx("decode audio"), plain(ui))
        .text(&tr.tx(" → "))
        .styled(&tr.tx("audio to MIDI"), plain(ui))
        .text(&tr.tx(" → "))
        .styled(&tr.tx("MIDI to guitar tabs"), plain(ui))
        .text(&tr.tx(". MIDI and MusicXML are the solid structured path. Guitar Pro is best-effort (placeholders never auto-save). Audio is a lead-biased multipitch draft (up to ~4 fretted voices) — always editable, never a perfect full-band multi-track auto-tab."));
    let words = w::column(ui)
        .gap(u * 2.0)
        .padding(Insets::all(u * 6.0))
        .fill_width()
        .child(eyebrow(ui, tr.tx("Upload")))
        .child(w::heading(ui, 1, tr.tx("Song → tabs")).style(Style::new().text_size(remedy_ui::style::Dp::Px(30.0))))
        .child(rich_label(ui, text).variant("muted").layout(|l| l.max_width = Length::Px(672.0)));
    let cover = |el: El| {
        el.layout(|l| {
            l.position = remedy_ui::layout::Position::Absolute;
            l.inset = Insets::all(0.0);
            l.width = Length::Percent(1.0);
            l.height = Length::Percent(1.0);
        })
    };
    let picture = cover(image(ui, grove_picture(), "", Fit::Cover).style(Style::new().opacity(0.3)));
    // `bg-gradient-to-t from-[var(--bg)] via-[var(--bg)]/85 to-[var(--bg)]/40`.
    let shade = cover(ui.el("shade").pass_through()).style(Style::new().background_layers(
        Gradient::parse_layers(
            "linear-gradient(to top, var(--bg), color-mix(in srgb, var(--bg) 85%, transparent), color-mix(in srgb, var(--bg) 40%, transparent))",
        )
        .unwrap_or_default(),
    ));
    w::card(ui).padding(Insets::all(0.0)).clip().fill_width().child(picture).child(shade).child(words)
}

fn pipeline(up: &Upload) -> El {
    let (ui, tr, p) = (&up.cx.ui, up.cx.tr, up.p);
    let u = ui.theme().spacing.unit;
    let ui2 = ui.clone();
    let steps = region(ui, move || (p.stage.get().map(ConvertStage::id), p.busy.get()), move |&(stage, busy)| {
        step_row(&ui2, tr, stage, busy)
    });
    let tip = RichText::new()
        .text(&tr.tx("Best results: dry single-note or clear guitar lead. Full-band mixes use stereo mid (+ side when hard-panned), "))
        .styled(&tr.tx("Auto stem"), strong(ui))
        .text(&tr.tx(" (HPSS lead / harmonic / mix / side), then a "))
        .styled(&tr.tx("pitch-engine race"), strong(ui))
        .text(&tr.tx("(Basic Pitch multipitch vs autocorrelation) — keeps up to ~4 fretted voices when detected; always edit by ear. Prefer MIDI/MusicXML when you have them."));
    let tip = w::row(ui)
        .gap(u * 1.5)
        .align(Align::Start)
        .fill_width()
        .child(w::icon(ui, Icon::Music, ui.theme().type_scale.small).style(Style::new().foreground(ColorRole::Accent)))
        .child(rich_label(ui, tip).variant("small").grow(1.0).layout(|l| l.min_width = Length::Px(0.0)));

    let hinted = |field: El, hint: Option<String>| {
        let col = w::column(ui).gap(u).child(field);
        flex_cell(
            match hint {
                Some(h) => col.child(small(ui, h)),
                None => col,
            },
            // Three to a row on a wide window (`sm:grid-cols-3`).
            280.0,
        )
    };
    let tempo = whole_number(ui, tr.tx("Tempo override (BPM)"), 0, 300, move || p.tempo.get(), move |v| {
        p.tempo.set(v.max(0.0))
    });
    let trim = whole_number(ui, tr.tx("Analyze first (seconds)"), 0, 600, move || p.trim.get(), move |v| {
        p.trim.set(v.max(0.0))
    });
    let pick = |label: &str, options: &[&str], sig: Signal<usize>| {
        choice(ui, tr.tx(label), options.iter().map(|o| tr.tx(o)).collect(), move || sig.get(), move |i| sig.set(i))
    };
    let settings = w::wrap(ui)
        .gap(u * 3.0)
        .fill_width()
        .child(hinted(tempo, Some(tr.tx("0 or empty = detect from audio"))))
        .child(hinted(trim, Some(tr.tx("0 = full file · default 90s for long mixes"))))
        .child(hinted(
            pick(
                "Full-band stem (HPSS)",
                &["Auto (default · race stems)", "Lead only", "Harmonic only", "Full mix (no HPSS · harder)"],
                p.stem,
            ),
            Some(tr.tx("Auto races lead / harmonic / mix (+ side on stereo) for the cleanest fretting draft")),
        ))
        .child(hinted(
            pick("Voices", &["Auto (default)", "Lock lead (mono)", "Keep multipitch"], p.voices),
            Some(tr.tx("Mono when the mix is muddy")),
        ))
        .child(hinted(pick("Swing feel", &["Straight", "Light swing", "Medium swing"], p.swing), None))
        .child(hinted(
            pick("Fret position", &["Auto continuity", "Prefer open (0–5)", "Prefer mid (5–7)"], p.position),
            None,
        ))
        .disabled(move || p.busy.get());
    card(ui).child(eyebrow(ui, tr.tx("Converter pipeline"))).child(steps).child(tip).child(settings)
}

/// The three steps, each waiting, current or done (`stageIndex`).
fn step_row(ui: &Ui, tr: crate::i18n::Tr, stage: Option<&'static str>, busy: bool) -> El {
    let u = ui.theme().spacing.unit;
    let ids = ["decode", "audio_to_midi", "midi_to_tabs"];
    let active: i32 = match stage {
        None | Some("idle") => -1,
        Some("done") => 3,
        Some("error") => -2,
        Some(s) => ids.iter().position(|i| *i == s).map_or(-1, |i| i as i32),
    };
    let labels = [tr.tx("1. Decode audio"), tr.tx("2. Audio to MIDI"), tr.tx("3. MIDI to tabs")];
    labels.into_iter().enumerate().fold(w::wrap(ui).gap(u * 2.0).fill_width(), |row, (i, label)| {
        let done = active > i as i32 || stage == Some("done");
        let current = active == i as i32 && busy;
        let mark = if current {
            w::spinner(ui, label.clone())
        } else {
            let glyph = if done { "✓".to_owned() } else { (i + 1).to_string() };
            w::text(ui, glyph)
                .variant("small")
                .width(18.0)
                .height(18.0)
                .style(Style::new().radius(9.0).border(if done { ColorRole::Accent } else { ColorRole::Muted }))
                .justify(remedy_ui::layout::Justify::Center)
        };
        let look = if done {
            Style::new()
                .border(ColorRole::Accent)
                .foreground(ColorRole::Accent)
                .background(ui.theme().colors.accent.with_alpha(0.1))
        } else if current {
            Style::new().border(ColorRole::Accent).foreground(ColorRole::Text)
        } else {
            Style::new().foreground(ColorRole::Muted)
        };
        let item = w::card(ui)
            .row()
            .gap(u * 2.0)
            .align(Align::Center)
            .padding(Insets::symmetric(u * 2.5, u * 3.0))
            .style(look)
            .child(mark)
            .child(w::text(ui, label).style(Style::new().weight(500.0)));
        row.child(flex_cell(item, 160.0))
    })
}

// ---- choosing a file -------------------------------------------------------------------------

fn drop_zone(up: &Upload) -> El {
    let (ui, tr, p) = (&up.cx.ui, up.cx.tr, up.p);
    let u = ui.theme().spacing.unit;
    let hint = RichText::new()
        .text(&tr.tx("Audio: "))
        .styled(AUDIO_FORMATS_LABEL, accent(ui))
        .text(&tr.tx(" → MIDI → tabs (Basic Pitch Apache-2.0 when the free model loads, else autocorrelation). Also: .mid · .midi · .musicxml · .mxl · .gp / .gp3–5 / .gpx / .gp7 / .gpif · .grtab.json (GP binary often needs MIDI/MusicXML export)."));
    let up1 = up.clone();
    let choose = icon_button_with_label(ui, Icon::Music, tr.tx("Choose audio or MIDI"), move || choose_file(&up1))
        .variant("primary");
    let converting = w::row(ui)
        .gap(u * 2.0)
        .align(Align::Center)
        .child(w::spinner(ui, tr.tx("Converting…")))
        .child(w::text(ui, tr.tx("Converting…")));
    let up2 = up.clone();
    let cancel = w::button(ui, tr.tx("Cancel"), move || cancel(&up2));
    let busy_row = visible_when(
        w::wrap(ui).gap(u * 3.0).align(Align::Center).justify(remedy_ui::layout::Justify::Center).child(converting).child(cancel),
        move || p.busy.get(),
    );
    let choose = visible_when(choose, move || !p.busy.get());
    let bar = visible_when(
        w::progress(ui, tr.tx("Converting…"), p.progress).layout(|l| l.max_width = Length::Px(420.0)),
        move || p.busy.get(),
    );
    let status_text = move || p.status.get().map(|m| tr.msg(&m)).unwrap_or_default();
    let status = visible_when(
        w::text(ui, status_text).variant("small").style(Style::new().mono(true).foreground(ColorRole::Accent)).semantics(
            move || {
                remedy_ui::a11y::Semantics::new(remedy_ui::a11y::Role::Status)
                    .label(status_text())
                    .live(remedy_ui::a11y::Live::Polite)
            },
        ),
        move || p.status.with(Option::is_some),
    );
    let up3 = up.clone();
    w::card(ui)
        .gap(u * 3.0)
        .padding(Insets::all(u * 8.0))
        .align(Align::Center)
        .fill_width()
        .style(Style::new().border_style(BorderStyle::Dashed).border_width(2.0))
        .child(w::icon(ui, Icon::Upload, 40.0).style(Style::new().foreground(ColorRole::Accent)))
        .child(w::text(ui, tr.tx("Drop audio here to convert")).style(Style::new().weight(500.0)))
        .child(rich_label(ui, hint).variant("muted").style(Style::new().text_align(remedy_ui::style::TextAlign::Center)))
        .child(choose)
        .child(busy_row)
        .child(bar)
        .child(status)
        .on_drop(
            move |drag, _| {
                if !drag.data.files.is_empty() && !p.busy.get_untracked().unwrap_or(true) {
                    DropEffect::Copy
                } else {
                    DropEffect::None
                }
            },
            move |drag, _, _| {
                if let Some(path) = drag.data.files.first() {
                    read_path(&up3, path.clone());
                }
            },
        )
}

/// The open dialog (`openMusicFileNative`: audio and tabs, audio only, tabs only).
fn choose_file(up: &Upload) {
    if up.p.busy.get_untracked().unwrap_or(true) {
        return;
    }
    let tr = up.cx.tr;
    let audio: Vec<String> = AUDIO_EXTENSIONS.iter().map(|e| (*e).to_owned()).collect();
    let tabs: Vec<String> = TAB_EXTENSIONS.iter().map(|e| (*e).to_owned()).collect();
    let mut dialog = FileDialog::default();
    dialog.title = tr.tx("Open song or tab");
    dialog.filters = vec![
        (tr.tx("Audio & tabs"), audio.iter().chain(&tabs).cloned().collect()),
        (tr.tx("Audio"), audio),
        (tr.tx("MIDI / MusicXML / GP"), tabs),
    ];
    let run = up.p.run.get_untracked().unwrap_or(0) + 1;
    up.p.run.set(run);
    let up = up.clone();
    up.cx.app.clone().file_dialog(None, dialog, move |paths| {
        if !up.removed.get() && up.p.run.get_untracked().ok() == Some(run)
            && let Some(path) = paths.into_iter().next()
        {
            read_path(&up, path);
        }
    });
}

/// Reads a chosen or dropped file off the UI thread, then converts it.
fn read_path(up: &Upload, path: std::path::PathBuf) {
    if up.removed.get() || up.p.busy.get_untracked().unwrap_or(true) {
        return;
    }
    let p = up.p;
    let run = p.run.get_untracked().unwrap_or(0) + 1;
    let name = path.file_name().map_or_else(|| "upload.bin".to_owned(), |n| n.to_string_lossy().into_owned());
    p.run.set(run);
    p.busy.set(true);
    p.error.set(None);
    p.status.set(None);
    up.cx.hold("conversion", true);
    let up2 = up.clone();
    let job = up.cx.app.background_cancellable(
        move |_| std::fs::read(&path),
        move |read| {
            if up2.removed.get() || p.run.get_untracked().ok() != Some(run) {
                return;
            }
            up2.job.borrow_mut().take();
            match read {
                Ok(bytes) => run_file(&up2, name, bytes),
                Err(_) => {
                    p.error.set(Some(Msg::new("Could not open file")));
                    p.stage.set(Some(ConvertStage::Error));
                    p.busy.set(false);
                    up2.cx.hold("conversion", false);
                }
            }
        },
    );
    *up.job.borrow_mut() = Some(job);
}

/// Stops the conversion under way and forgets it.
fn cancel(up: &Upload) {
    if let Some(job) = up.job.borrow_mut().take() {
        job.cancel();
    }
    let p = up.p;
    p.run.update(|r| *r += 1);
    p.busy.set(false);
    p.stage.set(None);
    p.status.set(None);
    p.progress.set(None);
    *up.source.borrow_mut() = None;
    up.cx.hold("conversion", false);
}

// ---- converting ------------------------------------------------------------------------------

/// The converter's settings, as the thread needs them.
#[derive(Clone, Copy)]
struct Settings {
    import: ImportSettings,
    tempo: Option<f64>,
    a4: f64,
    max_sec: Option<f64>,
    stem: StemKind,
    voices: VoiceMode,
    swing: SwingFeel,
}

/// `runFile`: everything is cleared, the stepper starts, and the file converts off the UI
/// thread; the result is shown, saved to Your tabs and counted as practice.
fn run_file(up: &Upload, name: String, bytes: Vec<u8>) {
    let (cx, p) = (&up.cx, up.p);
    if let Some(job) = up.job.borrow_mut().take() {
        job.cancel();
    }
    p.busy.set(true);
    p.error.set(None);
    p.breakdown.set(None);
    p.version.update(|v| *v += 1);
    p.saved.set(None);
    p.editing.set(false);
    p.progress.set(Some(0.0));
    p.drafts.set(Vec::new());
    let audio = is_audio_upload(&name, None);
    let bytes: Arc<[u8]> = Arc::from(bytes);
    *up.source.borrow_mut() = audio.then(|| (name.clone(), bytes.clone()));
    p.stage.set(Some(if audio { ConvertStage::Decode } else { ConvertStage::MidiToTabs }));
    p.status.set(Some(if audio {
        Msg::new("1/3 Decoding audio…")
    } else {
        Msg::new("Parsing {name}…").with("name", &name)
    }));
    cx.hold("conversion", true);

    // Fretting follows Profile's tuning (Drop D, custom, …) and the chosen hand position.
    let (tuning, a4) = cx.s.app.with_untracked(|a| (a.tuning(), a.a4)).unwrap_or_default();
    let untracked = |s: Signal<usize>| s.get_untracked().unwrap_or(0);
    let tempo = p.tempo.get_untracked().unwrap_or(0.0);
    let trim = p.trim.get_untracked().unwrap_or(90.0);
    let settings = Settings {
        import: ImportSettings { tuning, prefer_position: POSITIONS[untracked(p.position).min(2)] },
        tempo: (audio && tempo > 0.0).then_some(tempo),
        a4,
        max_sec: (audio && trim > 0.0).then_some(trim),
        stem: STEMS[untracked(p.stem).min(3)],
        voices: VOICES[untracked(p.voices).min(2)],
        swing: SWINGS[untracked(p.swing).min(2)],
    };
    let run = p.run.get_untracked().unwrap_or(0) + 1;
    p.run.set(run);
    let waker = remedy_ui::reactive::waker().ok();
    let host = cx.audio.host();
    let now = cx.iso_now();
    let up2 = up.clone();
    let job = cx.app.background_cancellable(
        move |cancelled| {
            let mut report = |stage: ConvertStage, message: Msg| {
                let Some(waker) = &waker else { return };
                let _ = waker.post(move || {
                    if p.run.get_untracked().ok() == Some(run) {
                        progress(p, stage, message);
                    }
                });
            };
            let stop = || cancelled.is_cancelled();
            // Cancel (the button, leaving the page) reaches the core's pitch loops too.
            let check = cancelled.clone();
            guitar_core::stop::with_stop(Arc::new(move || check.is_cancelled()), || {
                convert(name, &bytes, host, settings, &now, &stop, &mut report)
            })
        },
        move |out| {
            if !up2.removed.get() && p.run.get_untracked().ok() == Some(run) {
                finish(&up2, out);
            }
        },
    );
    *up.job.borrow_mut() = Some(job);
}

/// A step of the converter on the page (`onProgress`).
fn progress(p: Page, stage: ConvertStage, message: Msg) {
    let pct = message.vars.iter().find(|(k, _)| *k == "pct").and_then(|(_, v)| v.parse::<f32>().ok());
    let now = p.progress.get_untracked().ok().flatten().unwrap_or(0.0);
    let next = match (pct, stage) {
        (Some(v), _) => (v / 100.0).min(1.0),
        (None, ConvertStage::Decode) => 0.05,
        (None, ConvertStage::AudioToMidi) => now.max(0.15),
        (None, ConvertStage::MidiToTabs) => 0.9,
        (None, ConvertStage::Done) => 1.0,
        (None, _) => now,
    };
    p.progress.set(Some(next));
    p.stage.set(Some(stage));
    p.status.set(Some(message));
}

/// The conversion itself, on the background thread.
fn convert(
    name: String,
    bytes: &[u8],
    host: Option<crate::audio::Host>,
    s: Settings,
    now: &str,
    stop: &dyn Fn() -> bool,
    report: &mut dyn FnMut(ConvertStage, Msg),
) -> Converted {
    let lower = name.to_lowercase();
    let done = |result, drafts, replace| Converted { name: name.clone(), result, drafts, replace };
    if lower.ends_with(".mxl") {
        report(ConvertStage::MidiToTabs, Msg::new("Parsing MusicXML → tabs…"));
        let result = parse_mxl(bytes).map(|score| {
            let mut b = music_xml_to_breakdown(&score, &s.import);
            b.status_message = Some(Msg::new("MusicXML → tabs · ready"));
            b
        });
        if let Ok(b) = &result {
            report(ConvertStage::Done, b.status_message.clone().unwrap_or_else(|| Msg::new("Done")));
        }
        return done(result, Vec::new(), None);
    }
    let tab_file = lower.ends_with(".grtab") || lower.ends_with(".grtab.json");
    if tab_file || lower.ends_with(".json") {
        let text = String::from_utf8_lossy(bytes);
        match parse_imported_tab_file(text.trim_start_matches('\u{feff}'), now) {
            Some(tab) => {
                report(ConvertStage::MidiToTabs, Msg::new("MIDI → guitar tabs…"));
                let result = tab_breakdown(&tab, &s.import);
                if let Ok(b) = &result {
                    report(ConvertStage::Done, b.status_message.clone().unwrap_or_else(|| Msg::new("Done")));
                }
                return done(result, Vec::new(), Some(tab.id));
            }
            None if tab_file => return done(Err(Msg::new("Not a valid .grtab.json file.")), Vec::new(), None),
            // Other JSON goes the shipped way (a MIDI attempt, then "Unknown format").
            None => {}
        }
    }
    let opts = ConvertOpts {
        base: PcmToMidiOpts {
            tempo_bpm: s.tempo,
            a4: Some(s.a4),
            max_sec: s.max_sec,
            stem: Some(s.stem),
            ..PcmToMidiOpts::default()
        },
        voice_mode: s.voices,
        swing: s.swing,
        ..ConvertOpts::default()
    };
    let mut kept: Option<DecodedAudio> = None;
    let decode = |b: &[u8]| -> Result<DecodedAudio, Msg> {
        let host = host.as_ref().ok_or_else(|| Msg::new(crate::audio::START_FAILED))?;
        let audio = crate::audio::decode_audio(host, b, &name, stop)?;
        kept = Some(audio.clone());
        Ok(audio)
    };
    let result = breakdown_file(&name, None, bytes, decode, &opts, &s.import, report);
    // Per-stem drafts to compare (optional: a failure leaves them out).
    let drafts = match (&result, kept) {
        (Ok(_), Some(audio)) if !stop() => {
            let channels: Vec<&[f32]> = audio.channels.iter().map(Vec::as_slice).collect();
            let opts = StemDraftOpts {
                tempo_bpm: s.tempo,
                a4: Some(s.a4),
                max_sec: s.max_sec,
                voice_mode: s.voices,
                swing: s.swing,
                ..StemDraftOpts::default()
            };
            convert_stem_drafts(&channels, audio.sample_rate, &opts)
                .into_iter()
                .map(|d| StemRow { stem: d.stem.as_str(), score: d.score, notes: d.notes.len() })
                .collect()
        }
        _ => Vec::new(),
    };
    done(result, drafts, None)
}

/// A Your tabs export as an import: the tab's MIDI gives the key, explanation and plan, and
/// its own fretting is kept.
fn tab_breakdown(tab: &UserTab, s: &ImportSettings) -> Result<RemedyBreakdown, Msg> {
    let extra = MidiTabsExtra {
        kind: Some(tab.source_kind),
        status_message: Some(Msg::new("MIDI → tabs · ready")),
        ..MidiTabsExtra::default()
    };
    let b = midi_bytes_to_guitar_tabs(&user_tab_to_midi_bytes(tab), &tab.title, extra, s)?;
    let mut b = apply_score_to_breakdown(&b, &tab.score, &s.tuning);
    b.title.clone_from(&tab.title);
    if let Some(k) = tab.key_label.as_ref().filter(|k| !k.is_empty()) {
        b.key_label.clone_from(k);
    }
    Ok(b)
}

/// The conversion's result on the page.
fn finish(up: &Upload, out: Converted) {
    let (cx, p) = (&up.cx, up.p);
    up.job.borrow_mut().take();
    // Progress still on its way from the thread must not overwrite the result.
    p.run.update(|r| *r += 1);
    p.busy.set(false);
    p.progress.set(None);
    cx.hold("conversion", false);
    match out.result {
        Ok(b) => {
            p.stage.set(Some(if b.kind == ImportKind::Unknown { ConvertStage::Error } else { ConvertStage::Done }));
            p.drafts.set(out.drafts);
            // A tab file replaces only one of Your tabs that it came from, never a built-in.
            let replace = out.replace.as_deref().filter(|id| id.starts_with("user-"));
            let saved = persist(up, &b, Some(&out.name), replace);
            let ready = Msg::new("Ready · {count} notes").with("count", b.tab_notes.len());
            let base = b.status_message.clone().unwrap_or(ready);
            p.status.set(Some(if saved.is_some() {
                Msg::new("{base} · saved to Your tabs").with_msg("base", base)
            } else {
                base
            }));
            p.breakdown.set(Some(b));
            p.version.update(|v| *v += 1);
        }
        Err(e) => {
            p.error.set(Some(e));
            p.breakdown.set(None);
            p.version.update(|v| *v += 1);
            p.saved.set(None);
            p.stage.set(Some(ConvertStage::Error));
            p.status.set(None);
        }
    }
}

/// Saves a result to Your tabs (`persistBreakdown`): never a placeholder or an empty one.
fn persist(up: &Upload, b: &RemedyBreakdown, source_name: Option<&str>, replace: Option<&str>) -> Option<UserTab> {
    let (cx, p) = (&up.cx, up.p);
    let notes = [b.score.notes.len(), b.tab_notes.len(), b.tab.len()].into_iter().find(|n| *n > 0).unwrap_or(0);
    if b.is_placeholder || notes == 0 {
        p.saved.set(None);
        return None;
    }
    let (id, now) = (cx.new_id(), cx.iso_now());
    let mut tab = None;
    cx.s.tabs.update(|t| tab = t.save_from_breakdown(b, source_name, replace, &id[..8], &now));
    p.saved.set(tab.clone());
    if tab.is_some() {
        cx.record_practice();
    }
    tab
}

/// The tab to export: the saved one, else the result saved now.
fn export_tab(up: &Upload) -> Option<UserTab> {
    if let Some(t) = up.p.saved.get_untracked().ok().flatten() {
        return Some(t);
    }
    let b = up.p.breakdown.get_untracked().ok().flatten()?;
    persist(up, &b, None, None)
}

/// A save dialog for `file` (the web app's download).
fn save_file(up: &Upload, file: ExportFile, kind: String) {
    let ext = file.name.rsplit('.').next().unwrap_or("txt").to_owned();
    let mut dialog = FileDialog::default();
    dialog.title.clone_from(&kind);
    dialog.save = true;
    dialog.file_name = Some(file.name.clone());
    dialog.filters = vec![(kind, vec![ext])];
    let error = up.p.error;
    up.cx.app.file_dialog(None, dialog, move |paths| {
        let Some(path) = paths.into_iter().next() else { return };
        if let Err(e) = std::fs::write(&path, &file.bytes) {
            // The page may have gone while the dialog was open.
            let _ = error.try_set(Some(Msg::new("{detail}").with("detail", e)));
        }
    });
}

fn export_midi(up: &Upload) {
    let tr = up.cx.tr;
    let Some(b) = up.p.breakdown.get_untracked().ok().flatten() else { return };
    if let Some(bytes) = b.midi_bytes.clone() {
        let title = if b.title.is_empty() { "converted" } else { &b.title };
        let file = ExportFile { name: format!("{}.mid", file_base(title)), mime: "audio/midi", bytes };
        return save_file(up, file, tr.tx("MIDI"));
    }
    // Rebuilt from the score with its tempo when there is no file (after an edit).
    if let Some(tab) = export_tab(up) {
        save_file(up, user_tab_midi_file(&tab, None), tr.tx("MIDI"));
    }
}

fn export_grtab(up: &Upload) {
    if let Some(tab) = export_tab(up) {
        save_file(up, user_tab_file(&tab, None, &up.cx.iso_now()), up.cx.tr.tx("Export .grtab"));
    }
}

fn export_ascii(up: &Upload) {
    let tr = up.cx.tr;
    if let Some(tab) = export_tab(up) {
        save_file(up, ascii_tab_file(&tab, None, |m| tr.msg(m)), tr.tx("ASCII tab"));
    }
}

/// "Save copy" and "Save to Your tabs" (`onSaveAgain`).
fn save_again(up: &Upload) {
    let Some(b) = up.p.breakdown.get_untracked().ok().flatten() else { return };
    let saved = up.p.saved.get_untracked().ok().flatten();
    let source = saved.as_ref().and_then(|t| t.source_name.clone());
    let id = saved.as_ref().map(|t| t.id.clone());
    if let Some(tab) = persist(up, &b, source.as_deref(), id.as_deref()) {
        up.p.status.set(Some(Msg::new("Saved “{title}” to Your tabs").with("title", tab.title)));
    }
}

/// The editor's Save edits (`onEditorSave`).
fn save_edits(up: &Upload, score: TabScore) {
    let p = up.p;
    let Some(b) = p.breakdown.get_untracked().ok().flatten() else { return };
    let tuning = up.cx.s.app.with_untracked(|a| a.tuning()).unwrap_or_default();
    let next = apply_score_to_breakdown(&b, &score, &tuning);
    let saved = p.saved.get_untracked().ok().flatten();
    let source = saved.as_ref().and_then(|t| t.source_name.clone());
    let id = saved.as_ref().map(|t| t.id.clone());
    let tab = persist(up, &next, source.as_deref(), id.as_deref());
    let count = score.notes.len();
    p.status.set(Some(match tab {
        Some(t) => Msg::new("Edits saved · “{title}” · {count} notes").with("title", t.title).with("count", count),
        None => Msg::new("Edits applied · {count} notes").with("count", count),
    }));
    p.breakdown.set(Some(next));
    p.editing.set(false);
    p.version.update(|v| *v += 1);
}

// ---- the result --------------------------------------------------------------------------------

fn results(up: &Upload, b: &RemedyBreakdown, on: bool) -> El {
    let (cx, p) = (&up.cx, up.p);
    let (ui, tr, s) = (&cx.ui, cx.tr, cx.s);
    let u = ui.theme().spacing.unit;

    // The summary line.
    let mut line = b.key_label.clone();
    if let Some([num, den]) = b.time_sig {
        line.push_str(&tr.fx(" · {num}/{den}", &[("num", num.to_string()), ("den", den.to_string())]));
    }
    line.push(' ');
    line.push_str(&tr.fx("· ranking {pct}%", &[("pct", ((b.confidence * 100.0).round() as i64).to_string())]));
    let sort_only = tr.tx(" (sort only — not fret/rhythm accuracy)");
    let mut rest = String::from(" ");
    rest.push_str(&if b.kind == ImportKind::Audio {
        tr.tx("· audio→MIDI→tabs (draft)")
    } else {
        tr.fx("· {kind}", &[("kind", b.kind.id().to_owned())])
    });
    if b.editable {
        rest.push_str(&tr.tx(" · editable"));
    }
    if b.tempo_bpm != 0.0 {
        rest.push_str(&tr.fx(" · ♩={bpm}", &[("bpm", guitar_core::js::num(b.tempo_bpm))]));
    }
    if let Some(d) = b.detected_tempo_bpm.filter(|d| *d != 0.0 && *d != b.tempo_bpm) {
        rest.push_str(&tr.fx(" (detected {bpm})", &[("bpm", guitar_core::js::num(d))]));
    }
    if let Some(sec) = b.analyzed_sec.filter(|s| *s != 0.0) {
        rest.push_str(&tr.fx(" · {sec}s analyzed", &[("sec", format!("{sec:.0}"))]));
    }
    let muted_color = run(None, Some(ui.theme().colors.muted.with_alpha(0.8)));
    let summary = rich_label(ui, RichText::new().text(&line).styled(&sort_only, muted_color).text(&rest)).variant("muted");

    let (u1, u2, u3) = (up.clone(), up.clone(), up.clone());
    let midi = icon_button_with_label(ui, Icon::Download, tr.tx("MIDI"), move || export_midi(&u1));
    w::tooltip(&midi, tr.tx("MIDI with embedded tempo for truthful re-import"));
    let exports = w::wrap(ui)
        .gap(u * 2.0)
        .child(midi)
        .child(icon_button_with_label(ui, Icon::File, tr.tx("Export .grtab"), move || export_grtab(&u2)))
        .child(w::button(ui, tr.tx("ASCII tab"), move || export_ascii(&u3)).variant("quiet"));

    // Saved, or why it could not be.
    let saved_title = move || p.saved.with(|t| t.as_ref().map(|t| t.title.clone()));
    let failed = move || saved_title().is_some() && s.tabs.with(|t| t.persist_error.is_some());
    let persist_alert = visible_when(
        w::card(ui)
            .padding(Insets::symmetric(u * 2.0, u * 3.0))
            .fill_width()
            .style(Style::new().border(ColorRole::Danger))
            .child(
                w::text(ui, move || s.tabs.with(|t| t.persist_error.map(|e| tr.tx(e)).unwrap_or_default()))
                    .style(Style::new().foreground(ColorRole::Danger)),
            )
            .semantics(move || {
                let text = s.tabs.with(|t| t.persist_error.map(|e| tr.tx(e)).unwrap_or_default());
                remedy_ui::a11y::Semantics::new(remedy_ui::a11y::Role::Alert).label(text)
            }),
        failed,
    );
    let (c1, u4) = (cx.clone(), up.clone());
    let saved_box = visible_when(
        crate::view::accented(
            w::card(ui)
                .row()
                .gap(u * 2.0)
                .align(Align::Center)
                .padding(Insets::symmetric(u * 2.0, u * 3.0))
                .fill_width()
                .layout(|l| l.wrap = true),
        )
        .child(w::icon(ui, Icon::Check, ui.theme().type_scale.body).style(Style::new().foreground(ColorRole::Accent)))
        .child(
            w::text(ui, move || {
                tr.fx("Saved to Your tabs · {title}", &[("title", saved_title().unwrap_or_default())])
            })
            .style(Style::new().weight(500.0).foreground(ColorRole::Accent))
            .grow(1.0)
            .layout(|l| l.min_width = Length::Px(0.0)),
        )
        .child(
            icon_button_with_label(ui, Icon::Folder, tr.tx("Open in Library"), move || c1.go("/library?mine=1"))
                .variant("primary"),
        )
        .child(
            icon_button_with_label(ui, Icon::Check, tr.tx("Save copy"), move || save_again(&u4)).variant("quiet"),
        ),
        move || saved_title().is_some() && !failed(),
    );
    let warnings = b.warnings.iter().fold(w::column(ui).gap(u), |col, m| {
        col.child(small(ui, format!("⚠ {}", tr.msg(m))).style(Style::new().foreground(ColorRole::Accent)))
    });
    let explained = b.explanation.iter().fold(w::column(ui).gap(u * 1.5), |col, m| {
        col.child(muted(ui, format!("• {}", tr.msg(m))))
    });
    let plan = b.practice_plan.iter().enumerate().fold(w::column(ui).gap(u * 1.5), |col, (i, m)| {
        col.child(muted(ui, format!("{}. {}", i + 1, tr.msg(m))))
    });
    let explain = w::wrap(ui)
        .gap(u * 4.0)
        .fill_width()
        .child(flex_cell(w::column(ui).gap(u * 2.0).child(eyebrow(ui, tr.tx("What Remedy did"))).child(explained), 280.0))
        .child(flex_cell(w::column(ui).gap(u * 2.0).child(eyebrow(ui, tr.tx("Practice plan"))).child(plan), 280.0));
    let head = w::wrap(ui)
        .gap(u * 2.0)
        .fill_width()
        .align(Align::Start)
        .child(
            flex_cell(
                w::column(ui).gap(u * 0.5).child(crate::view::type_role(w::heading(ui, 2, b.title.clone()), true, 18.0, 700.0)).child(summary),
                220.0,
            ),
        )
        .child(exports);
    let summary_card = card(ui).child(
        w::row(ui)
            .gap(u * 3.0)
            .align(Align::Start)
            .fill_width()
            .child(w::icon(ui, Icon::Star, ui.theme().type_scale.body + 6.0).style(Style::new().foreground(ColorRole::Accent)))
            .child(
                w::column(ui)
                    .gap(u * 3.0)
                    .grow(1.0)
                    .layout(|l| l.min_width = Length::Px(0.0))
                    .child(head)
                    .child(persist_alert)
                    .child(saved_box)
                    .child(warnings),
            ),
    );
    let summary_card = summary_card.child(explain);

    // The tab, the drafts per stem, and the editor.
    let editing = p.editing;
    let label = tr.tx(if on { "Close editor" } else { "Edit tab" });
    let toggle = icon_button_with_label(ui, Icon::Note, label, move || editing.update(|e| *e = !*e));
    let toggle = if on { toggle } else { toggle.variant("quiet") };
    let u5 = up.clone();
    let tabs_head = w::wrap(ui)
        .gap(u * 2.0)
        .align(Align::Center)
        .justify(remedy_ui::layout::Justify::SpaceBetween)
        .fill_width()
        .child(eyebrow(ui, tr.tx("Guitar tabs")))
        .child(
            w::wrap(ui)
                .gap(u * 2.0)
                .child(toggle)
                .child(
                    icon_button_with_label(ui, Icon::Check, tr.tx("Save to Your tabs"), move || save_again(&u5))
                        .variant("quiet"),
                ),
        );
    let drafts = stem_drafts(up);
    let score = to_score(b);
    let shown = if on {
        let (u6, u7) = (up.clone(), up.clone());
        editor::tab_editor(
            cx,
            editor::EditorProps {
                score,
                title: b.title.clone(),
                tuning: cx.s.app.with_untracked(|a| a.tuning()).unwrap_or(guitar_core::theory::STANDARD_TUNING),
                source: up.source.borrow().clone(),
                on_save: Rc::new(move |s| save_edits(&u6, s)),
                on_cancel: Rc::new(move || u7.p.editing.set(false)),
            },
        )
    } else {
        tab_view(cx, &score, TabViewProps::default())
    };
    let tabs_card = card(ui).child(tabs_head).child(drafts).child(shown);

    // The key's scale on the neck.
    let scale = get_scale(if b.scale_id.is_empty() { "major" } else { &b.scale_id });
    let root = note_to_pc(&b.key.root).unwrap_or(0);
    let map = card(ui)
        .child(eyebrow(
            ui,
            // In the chosen language and note names, as the fretboard below names them.
            tr.fx(
                "Scale map — {root} {scale}",
                &[
                    ("root", crate::widgets::spell_note_token(&b.key.root, cx.s.app.with_untracked(|a| a.note_spelling).unwrap_or_default())),
                    ("scale", crate::present::scale_name(tr, scale.id, scale.name)),
                ],
            ),
        ))
        .child(fretboard(cx, FretboardProps::new(scale, root)));

    w::column(ui).gap(u * 4.0).fill_width().child(summary_card).child(tabs_card).child(map)
}

/// "Per-stem drafts (compare)", when the audio path made them.
fn stem_drafts(up: &Upload) -> El {
    let (ui, tr, p) = (&up.cx.ui, up.cx.tr, up.p);
    let u = ui.theme().spacing.unit;
    let rows = p.drafts.get_untracked().unwrap_or_default();
    if rows.is_empty() {
        return w::column(ui);
    }
    let list = rows.iter().fold(w::column(ui).gap(u), |col, d| {
        col.child(
            w::row(ui)
                .gap(u * 2.0)
                .fill_width()
                .justify(remedy_ui::layout::Justify::SpaceBetween)
                .child(small(ui, d.stem).style(Style::new().mono(true).foreground(ColorRole::Accent)))
                .child(
                    small(
                        ui,
                        tr.fx(
                            "score {score} · {count} notes",
                            &[("score", format!("{:.1}", d.score)), ("count", d.notes.to_string())],
                        ),
                    )
                    .style(Style::new().mono(true)),
                ),
        )
    });
    let mut note = tr.tx("Main tab used the winning stem/engine race. Re-convert with a forced stem if another draft looks cleaner.");
    if up.source.borrow().is_some() {
        note.push_str(&tr.tx(" Source bytes kept for re-runs this session."));
    }
    w::card(ui)
        .gap(u * 2.0)
        .padding(Insets::all(u * 3.0))
        .fill_width()
        .style(Style::new().background(ui.theme().colors.panel.with_alpha(0.4)))
        .child(eyebrow(ui, tr.tx("Per-stem drafts (compare)")))
        .child(list)
        .child(small(ui, note))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_names_and_scores() {
        assert_eq!(file_base("Test riff (MIDI) — v2"), "Test_riff_MIDI_v2");
        assert_eq!(file_base(&"x".repeat(60)).len(), 48);
        let b = RemedyBreakdown { title: "T".into(), tempo_bpm: 90.0, ..RemedyBreakdown::default() };
        assert_eq!(to_score(&b).tempo, Some(90.0));
    }
}
