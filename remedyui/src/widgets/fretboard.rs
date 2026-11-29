//! The scale fretboard (`components/Fretboard.tsx`) on the engine's neck: every note of the
//! scale marked (degrees or names), roots set apart, an optional five-fret box, the notes
//! sounding now ringed, and a tap that plays the note.

use guitar_core::app_store::NoteSpelling;
use guitar_core::theory::{ScaleDef, degree_of, pitch_class};
use remedy_ui::El;
use remedy_ui::music::{FretMark, FretPos, FretboardOptions, Inlays, MarkKind, fretboard as neck};
use remedy_ui::reactive::Signal;
use remedy_ui::widgets as w;

use crate::cx::Cx;
use crate::present;
use crate::view::{region, small};
use crate::widgets::spell_pitch_class;

/// Frets shown, as the web app shows them.
pub const FRETS: u32 = 15;

/// What the fretboard shows.
#[derive(Clone)]
pub struct FretboardProps {
    pub scale: &'static ScaleDef,
    /// The root's pitch class.
    pub root: i32,
    /// The first fret of a five-fret box, if one is shown.
    pub position: Option<u32>,
    pub show_degrees: bool,
    /// Taps play the note.
    pub interactive: bool,
    /// Pitch classes sounding now (play-along): they ring, and with
    /// `dim_inactive_while_playing` the other scale notes fade.
    pub active_pcs: Signal<Vec<u8>>,
    pub dim_inactive_while_playing: bool,
}

impl FretboardProps {
    pub fn new(scale: &'static ScaleDef, root: i32) -> FretboardProps {
        FretboardProps {
            scale,
            root,
            position: None,
            show_degrees: true,
            interactive: true,
            active_pcs: Signal::new(Vec::new()),
            dim_inactive_while_playing: true,
        }
    }
}

/// The pitch classes of `p`'s scale from its own intervals (a chord preview's tones, too).
fn scale_pcs(p: &FretboardProps) -> Vec<i32> {
    p.scale.intervals.iter().map(|i| pitch_class(p.root + i)).collect()
}

fn marks(p: &FretboardProps, tuning: &[i32], spelling: NoteSpelling, active: &[u8]) -> Vec<FretMark> {
    let pcs = scale_pcs(p);
    let playing = !active.is_empty();
    let mut out = Vec::new();
    for (string, &open) in tuning.iter().enumerate() {
        for fret in 0..=FRETS {
            let pc = pitch_class(open + fret as i32);
            if !pcs.contains(&pc) {
                continue;
            }
            let in_box = p.position.is_none_or(|b| fret == 0 || (b..=b + 4).contains(&fret));
            let sounding = active.contains(&(pc as u8));
            let label = match degree_of(pc, p.root, p.scale) {
                Some(d) if p.show_degrees => d.to_owned(),
                _ => spell_pitch_class(pc, spelling).to_owned(),
            };
            let mut mark = FretMark::at(string, fret).labeled(label);
            if pc == pitch_class(p.root) {
                mark = mark.kind(MarkKind::Root);
            }
            if playing && p.dim_inactive_while_playing && !sounding {
                mark = mark.dimmed(0.22);
            } else if !in_box && !sounding {
                mark = mark.dimmed(0.35);
            }
            out.push(mark);
        }
    }
    out
}

/// The fretboard, rebuilt when the tuning, the hand or the note names change in Profile.
pub fn fretboard(cx: &Cx, props: FretboardProps) -> El {
    let s = cx.s;
    let key = move || s.app.with(|a| (a.tuning(), a.lefty, a.note_spelling as u8));
    let c = cx.clone();
    region(&cx.ui, key, move |&(tuning, lefty, _)| {
        let (ui, tr) = (&c.ui, c.tr);
        let spelling = s.app.with_untracked(|a| a.note_spelling).unwrap_or_default();
        let p = props.clone();
        let shown =
            Signal::new(marks(&p, &tuning, spelling, &p.active_pcs.get_untracked().unwrap_or_default()));
        let classes = p.active_pcs;
        let mut options = FretboardOptions::default()
            .tuning(tuning.to_vec())
            .frets(FRETS)
            .left_handed(lefty)
            .inlays(Inlays::Custom { single: vec![3, 5, 7, 9, 15], double: vec![12] })
            .marks(shown)
            .sounding_classes(classes)
            .shaded(Signal::new(p.position.map(|b| (b, b + 4))))
            .read_only(!p.interactive);
        if p.interactive {
            let (c2, pcs) = (c.clone(), scale_pcs(&p));
            options = options.on_pick(move |pos: FretPos| {
                let midi = tuning.get(pos.string).copied().unwrap_or(40) + pos.fret as i32;
                if pcs.contains(&pitch_class(midi)) {
                    let _ = c2.audio.play_note(midi, 0.45, None, None);
                }
            });
        }
        let label = tr.fx(
            "{note} {scale} fretboard",
            &[
                ("note", spell_pitch_class(p.root, spelling).to_owned()),
                ("scale", present::scale_name(tr, p.scale.id, p.scale.name)),
            ],
        );
        let board = neck(ui, label, Signal::new(None), options);
        let p2 = p.clone();
        let board = board.bind(move || {
            let active = classes.get();
            shown.set(marks(&p2, &tuning, spelling, &active));
        });
        let mut caption = String::new();
        if lefty {
            caption.push_str(&tr.tx("Lefty · "));
        }
        caption.push_str(&tr.fx("frets 0–{n}", &[("n", FRETS.to_string())]));
        if let Some(b) = p.position {
            caption.push_str(
                &tr.fx(" · box {from}–{to}", &[("from", b.to_string()), ("to", (b + 4).to_string())]),
            );
        }
        w::column(ui)
            .gap(ui.theme().spacing.unit * 2.0)
            .fill_width()
            .child(w::column(ui).fill_width().scroll_x().child(board))
            .child(small(ui, caption))
    })
}
