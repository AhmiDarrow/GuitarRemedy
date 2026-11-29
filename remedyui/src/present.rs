//! Built-in content in the chosen language (`src/i18n/present.ts`). English gives the source
//! objects back unchanged; other languages take translated seeds plus shared templates.

use guitar_core::data::{
    DiagramSpec, LessonSegment, LessonTerm, LibraryItem, LibraryKind, PracticeGuide, SkillLevel,
    TeachingStep, WikiArticle,
};
use guitar_core::data::{Lesson, LessonPhase};

use crate::i18n::Tr;

fn pick<T: Clone>(items: &[T], day: u32) -> T {
    items[(day as usize + items.len()) % items.len()].clone()
}

fn v(name: &'static str, value: impl ToString) -> (&'static str, String) {
    (name, value.to_string())
}

/// `termSlug`.
pub fn term_slug(term: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in term.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if gap && !out.is_empty() {
                out.push('-');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    out
}

pub fn phase_label(tr: Tr, phase: LessonPhase) -> String {
    tr.tx(phase.label())
}

pub fn kind_label(tr: Tr, kind: LibraryKind) -> String {
    tr.tx(match kind {
        LibraryKind::Scale => "Scale",
        LibraryKind::Chord => "Chord",
        LibraryKind::Riff => "Riff",
        LibraryKind::Song => "Song",
        LibraryKind::Progression => "Progression",
    })
}

pub fn skill_label(tr: Tr, skill: SkillLevel) -> String {
    tr.tx(match skill {
        SkillLevel::Beginner => "Beginner",
        SkillLevel::Intermediate => "Intermediate",
        SkillLevel::Advanced => "Advanced",
    })
}

pub fn scale_name(tr: Tr, id: &str, name: &str) -> String {
    tr.tx_key(&format!("scale.{id}.name"), name, &[])
}

pub fn chord_name(tr: Tr, id: &str, name: &str) -> String {
    tr.tx_key(&format!("chord.{id}.name"), name, &[])
}

pub fn tuning_name(tr: Tr, id: &str, name: &str) -> String {
    tr.tx_key(&format!("tuning.{id}.name"), name, &[])
}

/// A lesson's own fields in the chosen language (`presentSeed`).
#[derive(Clone, Debug, PartialEq)]
pub struct Seed {
    pub title: String,
    pub goals: Vec<String>,
    pub drills: Vec<String>,
    pub theory: String,
    pub mastery: String,
}

pub fn seed(tr: Tr, lesson: &Lesson) -> Seed {
    let day = lesson.day;
    let each = |kind: &str, items: &[String]| -> Vec<String> {
        items
            .iter()
            .enumerate()
            .map(|(i, s)| tr.tx_key(&format!("lesson.{day}.{kind}.{i}"), s, &[]))
            .collect()
    };
    Seed {
        title: tr.tx_key(&format!("lesson.{day}.title"), &lesson.title, &[]),
        goals: each("goal", &lesson.goals),
        drills: each("drill", &lesson.drills),
        theory: tr.tx_key(&format!("lesson.{day}.theory"), &lesson.theory_bite, &[]),
        mastery: tr.tx_key(&format!("lesson.{day}.mastery"), &lesson.mastery_check, &[]),
    }
}

/// A lesson's title alone.
pub fn lesson_title(tr: Tr, lesson: &Lesson) -> String {
    tr.tx_key(&format!("lesson.{}.title", lesson.day), &lesson.title, &[])
}

fn topic_from_title(title: &str) -> String {
    match title.split_once('—') {
        Some((_, rest)) => rest.trim().to_owned(),
        None => title.to_owned(),
    }
}

fn preview_line(tr: Tr, drills: &[String]) -> String {
    match drills.first() {
        Some(d) => tr.fx("Light preview: {drill}", &[v("drill", d)]),
        None => tr.tx("60 seconds of whatever felt hard yesterday — half speed."),
    }
}

fn warmup_block(tr: Tr, phase: LessonPhase, day: u32, drills: &[String]) -> (String, Vec<String>) {
    let base = || {
        vec![
            tr.tx("Open strings low→high, then high→low — name them if you can."),
            tr.tx("Shake out fretting hand 10 seconds. Thumb behind the neck, not strangling it."),
        ]
    };
    let preview = preview_line(tr, drills);
    let with = |mut a: Vec<String>, b: Vec<String>| {
        a.extend(b);
        a
    };
    match phase {
        LessonPhase::Basics => (
            tr.tx("We start gentle. Buzz and muted notes are information, not failure."),
            with(
                base(),
                vec![
                    if day == 1 {
                        tr.tx("Keep the fretting hand off the strings. Let each open note ring.")
                    } else {
                        tr.tx("Finger taps on frets 1–4 of the high E, no rush.")
                    },
                    preview,
                ],
            ),
        ),
        LessonPhase::Chords => (
            tr.tx("Warm the shapes you’ll need. Clean first — tempo later."),
            with(
                base(),
                vec![
                    tr.tx("Form yesterday’s easiest chord, strum once per beat for 30s."),
                    tr.tx("Air-change to today’s first shape without fretting — muscle map first."),
                    tr.tx("Soft downstrokes only, tempo you can hum."),
                ],
            ),
        ),
        LessonPhase::Scales => (
            tr.tx("Wake the fretting hand with spider motion, then touch today’s root."),
            vec![
                tr.tx("1-2-3-4 chromatic on one string, then reverse — slow."),
                tr.tx("Find today’s root note and pulse it on quarter notes for 20s."),
                preview,
            ],
        ),
        LessonPhase::Rhythm => (
            tr.tx("Body first. If your foot isn’t steady, the right hand won’t be either."),
            vec![
                tr.tx("Tap quarter notes with your foot for 30s (no guitar)."),
                tr.tx("Muted strums on open strings: down only, then down-up."),
                tr.tx("Count 1 & 2 & 3 & 4 & out loud while you strum ghosts."),
            ],
        ),
        LessonPhase::Lead => (
            tr.tx("Loose hands, singing brain. Warm vibrato and bends gently."),
            vec![
                tr.tx("Long tones on one fretted note — try a tiny vibrato."),
                tr.tx("Half-step bend on G string (careful) — match pitch if you can."),
                preview,
            ],
        ),
        LessonPhase::Repertoire => (
            tr.tx("Song day warm-up: touch the key sections lightly, no hero takes yet."),
            with(
                base(),
                vec![
                    tr.tx("Hum or sing the melody once before fretting it."),
                    tr.tx("Play only the intro or first phrase — soft dynamics."),
                    preview,
                ],
            ),
        ),
    }
}

fn teach_you_do(tr: Tr, phase: LessonPhase, day: u32, goals: &[String]) -> Vec<String> {
    let focus = tr.tx(match phase {
        LessonPhase::Chords => {
            "Build the shape finger-by-finger; pluck strings one at a time before strumming."
        }
        LessonPhase::Scales => "Trace the shape on the neck with your eyes before you play it.",
        LessonPhase::Rhythm => "Count a bar out loud, then add the guitar on the same grid.",
        LessonPhase::Lead => "Sing or hum a 3–4 note version before you fret it.",
        LessonPhase::Repertoire => "Name the section you’re serving (intro, verse, chorus) before you play.",
        LessonPhase::Basics => "Watch your hands 20 seconds — fix one tense spot, not ten.",
    });
    let win = match goals.first() {
        Some(g) => tr.fx("Hold this win in mind: {goal}", &[v("goal", g)]),
        None => pick(
            &[
                tr.tx("Metronome quieter than you are."),
                tr.tx("Sharp pain = stop. Tired is fine; injury is not."),
                tr.tx("When one note rings clean, notice it. That’s the win."),
            ],
            day,
        ),
    };
    vec![tr.tx("Read the idea once, then put your hands on the guitar."), focus, win]
}

fn jam_ideas(tr: Tr, phase: LessonPhase) -> Vec<String> {
    let pair = |a: &str, b: &str| vec![tr.tx(a), tr.tx(b)];
    match phase {
        LessonPhase::Basics => pair(
            "Tiny song: 4 open-string hits, 4 fretted notes, repeat.",
            "Play, rest a bar, answer yourself.",
        ),
        LessonPhase::Chords => pair(
            "Campfire loop: 4 beats per chord. Miss a change? Keep the strum arm moving.",
            "Same shapes, two volumes — soft then bigger.",
        ),
        LessonPhase::Scales => pair(
            "Only 3 notes for a whole minute. Make rhythm do the work.",
            "Question up high, answer down low — leave rests.",
        ),
        LessonPhase::Rhythm => {
            pair("4 bars pattern A, 4 bars B, back to A.", "Drop out on bar 4 on purpose — silence counts.")
        }
        LessonPhase::Lead => {
            pair("Same 4 notes, new rhythm each bar for 8 bars.", "End every phrase on the root or the 3rd.")
        }
        LessonPhase::Repertoire => pair(
            "Full section — no stopping. Flub? Recover like a show.",
            "One phone take. Listen once kind, once with a note.",
        ),
    }
}

fn arrive_coach(tr: Tr, day: u32) -> String {
    pick(
        &[
            tr.tx("Sit tall, shoulders soft. Guitar on the leg that feels natural. Take one slow breath before you touch a string."),
            tr.tx("Check tuning quickly if you can — in-tune practice trains your ear without trying."),
            tr.tx("Phone face-down (except for the metronome). This half-hour is just you and the neck."),
        ],
        day,
    )
}

fn mistake_list(tr: Tr, phase: LessonPhase, day: u32) -> Vec<String> {
    if day == 1 {
        return vec![
            tr.tx("Hunching over — bring the guitar up, don’t dive down."),
            tr.tx("Right hand floating; rest near the bridge lightly if it helps."),
            tr.tx("Skipping string names because it feels childish — it’s not."),
        ];
    }
    let list: [&str; 3] = match phase {
        LessonPhase::Basics => [
            "Death-grip fretting — use just enough pressure to sound the note.",
            "Looking only at fretting hand; glance at strum arm too.",
            "Skipping open-string naming — it pays rent later.",
        ],
        LessonPhase::Chords => [
            "Rushing the change and landing a mutiny of muted strings.",
            "Collapsed wrist / thumb over the top choking the neck.",
            "Strumming strings that shouldn’t ring (especially low E on C/D shapes).",
        ],
        LessonPhase::Scales => [
            "Running the box with no rhythm — always put a pulse under it.",
            "Ignoring chord tones when “improvising.”",
            "Tense pinky — let it hover relaxed when idle.",
        ],
        LessonPhase::Rhythm => [
            "Speeding up on the easy bars and dragging on the hard ones.",
            "Upstrokes weaker than downstrokes with no intention.",
            "Holding breath — breathe on bar lines.",
        ],
        LessonPhase::Lead => [
            "Too many notes because silence feels scary — silence is confident.",
            "Bending without a target pitch.",
            "No dynamics — try half the volume on the answer phrase.",
        ],
        LessonPhase::Repertoire => [
            "Restarting from the top after every mistake (practice mid-song recoveries).",
            "Only practicing the fun section; transitions need reps too.",
            "Chasing a perfect take instead of a honest keepable one.",
        ],
    };
    let list: Vec<String> = list.iter().map(|s| tr.tx(s)).collect();
    vec![pick(&list, day), pick(&list, day + 1), pick(&list, day + 2)]
}

fn minutes_for(lesson: &Lesson, id: &str) -> f64 {
    lesson.private_lesson.segments.iter().find(|s| s.id == id).map_or(0.0, |s| s.minutes)
}

fn segment(
    id: &str,
    name: &str,
    minutes: f64,
    coach: String,
    you_do: Vec<String>,
    tip: Option<String>,
) -> LessonSegment {
    LessonSegment { id: id.to_owned(), name: name.to_owned(), minutes, coach, you_do, tip }
}

/// `presentLesson`: English gives the lesson back; other languages rebuild the fields Learn
/// shows.
pub fn lesson(tr: Tr, lesson: &Lesson) -> Lesson {
    if tr.is_english() {
        return lesson.clone();
    }
    let seed = seed(tr, lesson);
    let day = lesson.day;
    let (warm_coach, warm_you_do) = warmup_block(tr, lesson.phase, day, &seed.drills);
    let guided_drills = if seed.drills.len() >= 3 {
        seed.drills.clone()
    } else {
        let mut d = seed.drills.clone();
        d.push(tr.tx("Repeat the cleanest take twice"));
        d.push(tr.tx("Half-speed pass with a metronome"));
        d
    };
    let topic = topic_from_title(&seed.title);
    let goal = |i: usize, fallback: &str| seed.goals.get(i).cloned().unwrap_or_else(|| tr.tx(fallback));
    let segments = vec![
        segment(
            "arrive",
            "Arrive & set intention",
            minutes_for(lesson, "arrive"),
            arrive_coach(tr, day),
            vec![
                goal(0, "One clean win today."),
                goal(1, "Stay relaxed."),
                tr.tx("Metronome or foot tap ready. Water nearby."),
            ],
            None,
        ),
        segment(
            "warmup",
            "Warm-up",
            minutes_for(lesson, "warmup"),
            warm_coach,
            warm_you_do,
            Some(tr.tx("If something hurts sharply, stop. Dull fatigue = shake out and slow down.")),
        ),
        segment(
            "teach",
            "Teach — the idea",
            minutes_for(lesson, "teach"),
            tr.fx(
                "{theory} Try the idea slowly, then explain what you heard in your own words.",
                &[v("theory", &seed.theory)],
            ),
            teach_you_do(tr, lesson.phase, day, &seed.goals),
            Some(tr.tx("One focus beats five half-focuses.")),
        ),
        segment(
            "guided",
            "Guided practice",
            minutes_for(lesson, "guided"),
            tr.fx(
                "Practice: {title}. Work through one exercise at a time. Begin with: {drill} Repeat slowly and change only one thing when a note is unclear.",
                &[v("title", &seed.title), v("drill", seed.drills.first().map_or("", String::as_str))],
            ),
            guided_drills,
            Some(tr.tx("8/10 clean reps → nudge tempo a little. If form slips, stay put.")),
        ),
        segment(
            "jam",
            "Jam / song time",
            minutes_for(lesson, "jam"),
            tr.fx(
                "Jam time for \"{topic}\". Play something that sounds like music — not another drill checklist.",
                &[v("topic", &topic)],
            ),
            vec![
                if day == 1 {
                    tr.tx("Pluck low E on count 1, A on count 3, then D on the next count 1. Let the open strings ring and repeat.")
                } else {
                    pick(&jam_ideas(tr, lesson.phase), day)
                },
                match seed.goals.get(1) {
                    Some(g) => tr.fx("Keep this nearby: {goal}", &[v("goal", g)]),
                    None => tr.tx("Keep your foot tapping the whole time."),
                },
                tr.tx("Last 60s: simplest clean version. Victory lap."),
            ],
            Some(tr.tx("If you freeze, one note in time until your brain comes back.")),
        ),
        segment(
            "cooldown",
            "Cool-down & win check",
            minutes_for(lesson, "cooldown"),
            tr.tx("Cool-down. Soft hands, short check, done."),
            vec![
                tr.tx("Soft open strings or one gentle chord for 30–45s."),
                tr.fx("Quick check — could you do this yet? {mastery}", &[v("mastery", &seed.mastery)]),
                tr.tx("Stretch fretting hand, shake the picking arm. One note to yourself: what felt good."),
            ],
            None,
        ),
    ];
    let mut out = lesson.clone();
    out.private_lesson.segments = segments;
    out.private_lesson.common_mistakes = mistake_list(tr, lesson.phase, day);
    out.private_lesson.win_condition = seed.mastery.clone();
    out.title = seed.title;
    out.goals = seed.goals;
    out.drills = seed.drills;
    out.theory_bite = seed.theory;
    out.mastery_check = seed.mastery;
    out
}

/// `presentSteps`.
pub fn steps(tr: Tr, lesson: &Lesson) -> Vec<TeachingStep> {
    if tr.is_english() {
        return lesson.steps.clone();
    }
    let day = lesson.day;
    lesson
        .steps
        .iter()
        .enumerate()
        .map(|(i, step)| {
            if day <= 14 {
                TeachingStep {
                    title: tr.tx_key(&format!("step.{day}.{i}.title"), &step.title, &[]),
                    instruction: tr.tx_key(&format!("step.{day}.{i}.instruction"), &step.instruction, &[]),
                }
            } else {
                TeachingStep {
                    title: tr.fx("Practice {n}", &[v("n", i + 1)]),
                    instruction: tr.tx_key(&format!("lesson.{day}.drill.{i}"), &step.instruction, &[]),
                }
            }
        })
        .collect()
}

/// `presentGuide`.
pub fn guide(tr: Tr, lesson: &Lesson) -> PracticeGuide {
    let g = &lesson.guide;
    if tr.is_english() {
        return g.clone();
    }
    let day = lesson.day;
    if day <= 14 {
        let example = if day <= 7 {
            tr.tx_key(&format!("guide.{day}.example"), &g.example, &[])
        } else {
            steps(tr, lesson).iter().map(|s| s.instruction.as_str()).collect::<Vec<_>>().join(" ")
        };
        return PracticeGuide {
            example,
            listen: tr.tx_key(&format!("guide.{day}.listen"), &g.listen, &[]),
            rescue: tr.tx_key(&format!("guide.{day}.rescue"), &g.rescue, &[]),
        };
    }
    let drill = seed(tr, lesson).drills.first().cloned().unwrap_or_default();
    let phase = lesson.phase.id();
    PracticeGuide {
        example: tr.fx(
            "{drill} First try it once slowly. Identify the smallest part that breaks down, practice that part three times, then put it back into the whole exercise.",
            &[v("drill", drill)],
        ),
        listen: tr.tx_key(&format!("guide.phase.{phase}.listen"), &g.listen, &[]),
        rescue: tr.tx_key(&format!("guide.phase.{phase}.rescue"), &g.rescue, &[]),
    }
}

/// `presentTerms`.
pub fn terms(tr: Tr, lesson: &Lesson) -> Vec<LessonTerm> {
    lesson
        .terms
        .iter()
        .map(|t| {
            if tr.is_english() {
                return t.clone();
            }
            let slug = term_slug(&t.term);
            let mut out = t.clone();
            out.term = tr.tx_key(&format!("term.{slug}.term"), &t.term, &[]);
            out.meaning = tr.tx_key(&format!("term.{slug}.meaning"), &t.meaning, &[]);
            out
        })
        .collect()
}

/// `presentArticle`.
pub fn article(tr: Tr, a: &WikiArticle) -> WikiArticle {
    let mut out = a.clone();
    if !tr.is_english() {
        out.title = tr.tx_key(&format!("wiki.{}.title", a.id), &a.title, &[]);
        out.summary = tr.tx_key(&format!("wiki.{}.summary", a.id), &a.summary, &[]);
        out.body = tr.tx_key(&format!("wiki.{}.body", a.id), &a.body, &[]);
    }
    out
}

/// `presentCategory`: (label, blurb).
pub fn category(tr: Tr, id: &str, label: &str, blurb: &str) -> (String, String) {
    if tr.is_english() {
        return (label.to_owned(), blurb.to_owned());
    }
    (
        tr.tx_key(&format!("wiki.cat.{id}.label"), label, &[]),
        tr.tx_key(&format!("wiki.cat.{id}.blurb"), blurb, &[]),
    )
}

/// A library item's title alone.
pub fn library_title(tr: Tr, item: &LibraryItem) -> String {
    tr.tx_key(&format!("lib.{}.title", item.id), &item.title, &[])
}

/// `presentLibraryItem`.
pub fn library_item(tr: Tr, item: &LibraryItem) -> LibraryItem {
    if tr.is_english() {
        return item.clone();
    }
    let mut out = item.clone();
    out.title = library_title(tr, item);
    out.description = tr.tx_key(&format!("lib.{}.description", item.id), &item.description, &[]);
    if let Some(tab) = &mut out.tab {
        tab.title = if tab.title == item.title {
            out.title.clone()
        } else {
            tr.tx_key(&format!("lib.{}.tab", item.id), &tab.title, &[])
        };
    }
    out
}

/// `presentDiagram`: titles and captions; notes and fret marks stay in notation.
pub fn diagram(tr: Tr, spec: &DiagramSpec) -> DiagramSpec {
    if tr.is_english() {
        return spec.clone();
    }
    let mut out = spec.clone();
    out.title = match spec.title.strip_prefix("Power chord ") {
        Some(name) if !name.is_empty() => tr.fx("Power chord {name}", &[v("name", name)]),
        _ => tr.tx(&spec.title),
    };
    if let Some(caption) = &spec.caption {
        let open = caption.strip_suffix(" open shape · standard tuning.").filter(|c| !c.is_empty());
        let scale = caption.strip_suffix(" — roots marked R.").and_then(|c| {
            let (root, name) = c.split_once(' ')?;
            let mut chars = root.chars();
            let letter = chars.next().filter(|l| ('A'..='G').contains(l))?;
            let acc: String = chars.collect();
            (acc.is_empty() || acc == "#" || acc == "b").then(|| (format!("{letter}{acc}"), name.to_owned()))
        });
        out.caption = Some(match (open, scale, &spec.scale_id) {
            (Some(chord), _, _) => tr.fx("{chord} open shape · standard tuning.", &[v("chord", chord)]),
            (None, Some((root, name)), Some(id)) => tr.fx(
                "{root} {scale} — roots marked R.",
                &[v("root", root), v("scale", tr.tx_key(&format!("scale.{id}.name"), &name, &[]))],
            ),
            _ => tr.tx(caption),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::term_slug;

    #[test]
    fn slugs_like_the_web_app() {
        assert_eq!(term_slug("Open string"), "open-string");
        assert_eq!(term_slug("  I–IV–V (1-4-5) "), "i-iv-v-1-4-5");
        assert_eq!(term_slug("BPM"), "bpm");
    }
}
