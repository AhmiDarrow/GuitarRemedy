# Writing a page

Each page is one module in `src/pages/` with one function,
`pub fn build(cx: &Cx, route: &Route) -> El`, already wired into navigation by
`src/pages/mod.rs`. Fill your module; you should not need to edit shared files. The
shipped React page of the same name (`src/pages/*Page.tsx` at the repo root) is the
specification: same sections, same text (catalog keys), same behaviour.

## The context (`src/cx.rs`)

`Cx` is cheap to clone; capture clones in closures.

| Field / method | What it is |
|---|---|
| `cx.ui`, `cx.app` | The window's `Ui` and the `App` (`data_dir`, `background`, `after`, `open_url`, dialogs) |
| `cx.tr` | The language (`Tr`, below) |
| `cx.s.app` | `Signal<AppState>` (`guitar_core::app_store`): profile, tuning, A4, BPM, metronome settings, favorites, lesson progress, streak, locale, note spelling |
| `cx.s.lessons` | `Signal<LessonState>`: lesson drafts, self-checks, reviews |
| `cx.s.practice` | `Signal<PracticeState>`: practice goal, the timer, the journal |
| `cx.s.tabs` | `Signal<UserTabsStore>`: Your tabs |
| `cx.audio` | The audio service (below) |
| `cx.left` | `Signal<u64>` bumped when the app is hidden, suspended or closing: stop microphones and playback then (the web app's `visibilitychange`) |
| `cx.now_ms()`, `cx.today()`, `cx.iso_now()`, `cx.new_id()` | The clock (tests set it), local `YYYY-MM-DD`, ISO time for the core's `now` arguments, a random id |
| `cx.start_practice(title, minutes)`, `cx.record_practice()` | The practice timer and the streak |

| `cx.hold(reason, on)`, `cx.in_progress()` | Work in progress the app must not restart over (below) |
| `cx.update` | The updater (`src/update.rs`); About shows `update::section(cx)` |

Change a store with `cx.s.app.update(|a| a.set_bpm(96.0))`, using the core's methods.
Every change is saved (atomically) to the data folder; never write the files yourself.
Read a store inside a closure (`move || cx.s.app.with(|a| a.bpm)`) and the text or
binding follows it.

## Navigation

- `cx.go("/learn/3")`, `cx.go("/library?item=<id>")` (encode with
  `pages::home::encode_component`), `cx.go("/wiki/<slug>")`.
- The web app's `location.state` is the route state: `cx.go_with(path, "key=value&...")`,
  read with `cx.route_state("key")`. Practice's tool: `cx.go_tool("tuner")`, read with
  `cx.route_tool()` (`fretboard`, `metronome`, `tuner`).
- Route parameters: `pages::param(route, "/learn/:day", "day")`; queries: `route.query("item")`.
- `cx.router` is the engine's `Router` (back, forward, replace).
- The page is rebuilt on every route change and on a language switch, so build text with
  `tr` directly; use closures only for what changes while the page is shown.

## Text (`src/i18n.rs`, `src/present.rs`)

The catalogs are the shipped JSON files, built in. `tr` follows the web app's runtime:

- `tr.tx("English text")` and `tr.fx("Day {day}", &[("day", day.to_string())])`: interface
  text keyed by its English (`tx()`). A test checks every literal you pass is a key of
  `src/i18n/messages/en.json`, so copy strings exactly from the `.tsx` (curly quotes too).
- `tr.tx_key("lesson.3.title", english, &[])`: keyed content (`txKey`).
- `tr.count("savedTabs", n as f64, &[])`: plurals (`tCount`).
- `tr.msg(&msg)`: a core `Msg`, nested ones included.
- `tr.day_stamp("2026-11-28")`, `tr.weekday_short(0)`: dates.
- Built-in content in the chosen language: `present::lesson`, `steps`, `guide`, `terms`,
  `article`, `category`, `library_item`, `diagram`, `lesson_title`, `library_title`,
  `phase_label`, `kind_label`, `skill_label`, `scale_name`, `chord_name`, `tuning_name`
  (the functions of `present.ts`).
- Note names: `widgets::spell_pitch_class`, `widgets::spell_note_token`.

## Audio (`src/audio.rs`)

One `Audio` for the whole app, with the shipped single-owner session (`Owner::Metronome`,
`Tabs`, `Scale`): `claim(owner)` stops the metronome when someone else takes over and
hard-stops scheduled notes when leaving tabs or a scale; `release(owner)` frees it.
`audio.owner()` is tracked: bind to it to stop your player when another takes over.

- `play_note(midi, seconds, at, a4)`: a tap (no session), at the playback A4 by default.
- `play_scale`, `play_chord`, `play_progression`, `play_plan`: core `synth_plan` schedules,
  taking `Owner::Scale`; the optional callback gets each `Highlight` on the audio clock
  (fretboard play-along). They return the length in seconds.
- `now()`, `schedule_draw(at, f)`, `cancel_draw()`, `stop_all_notes()`, `generation()`: the
  pieces `TabView` schedules with (`Tone.now`, `Tone.Draw`).
- `start_metronome(config, on_beat)`, `stop_metronome(keep_session)`, `metronome_running()`,
  `play_click(kind)`: the core metronome's clicks.
- `Mic::open(&host)`: microphone windows for `guitar_core::tuner::LiveTuner`
  (`set_fft_size(tuner.wanted_fft_size())`, poll `windows()` from a timer, `sample_rate()`,
  `failure()` for `format_mic_permission_error`). The tuner keeps its own A4: pass it to
  the tuner, not to `audio.set_a4`.
- `decode_audio(&host, bytes, name, cancelled)`: channels at the file's own rate for
  `guitar_core::breakdown`; call it off the UI thread (`cx.app.background`).

`cx.audio.host()` is the `MediaHost` (the test's fake in tests).

## Shared widgets (`src/widgets/`)

- `tab_view::tab_view(cx, &score, TabViewProps { title, stop_token, on_playing_change })`:
  the complete `TabView` with phrase practice.
- `tab_editor::tab_editor(cx, EditorProps { score, title, tuning, source, on_save, on_cancel })`:
  the complete `TabEditor` (A/B strip when `source` holds the recording); it holds
  `"unsaved-tab"` itself while the draft differs.
- `fretboard::fretboard(cx, FretboardProps::new(get_scale(id), root_pc))` with `position`,
  `show_degrees`, `interactive`, `active_pcs` (a `Signal<Vec<u8>>` you set from
  highlights) and `dim_inactive_while_playing`.
- `scale_picker::scale_picker(cx, root: Signal<i32>, scale: Signal<String>)`.
- `practice_plan::{plan, journal, preferences, review_queue}`, `language_picker`,
  `note_spelling_picker`.
- `src/view.rs`: `region` (rebuild a part when a key changes), `visible_when`, `linked`,
  `card`, `coach_card`, `eyebrow`, `muted`, `small`, `tile`, `action` (a button whose label
  wraps), `stat`, `whole_number` (`NumberInput integer`), `choice` (a `<select>`),
  `checkbox`, `text_field`.

Keep everything inside the window at 360 px: long labels go in `action`, rows in `w::wrap`,
wide content (a neck, a tab) in a `scroll_x` column. Overlays use the engine's `popover`,
`modal` and `place_near`, which stay inside the window.

## Work in progress and updates

An update installs when the player presses Install and restarts the app, but never while
work is in progress. The
practice timer and the audio session count by themselves. Anything else your page does that a
restart would lose or cut off, hold it: `cx.hold("microphone", true)` when the tuner starts
listening and `cx.hold("microphone", false)` when it stops; the same for a song conversion
(`"conversion"`), an unsaved tab edit (`"unsaved-tab"`), a recording. Release it when the work
ends and in `El::on_removed` of your page, so a page left mid-work does not block updates
forever. A waiting update installs as soon as nothing is held.

## Comparing with the web app

`tools/capture-web.mjs` screenshots the shipped web app at the port's sizes and states (see
its header): build and serve the web app, then run it with `PW_DIR` pointing at a
folder outside the repo with `playwright-core` installed (Edge is used):

```text
npm ci && npm run build
npx vite preview --port 4319 --strictPort      # in a second shell, from the repo root
PW_DIR=<folder with playwright-core> node remedyui/tools/capture-web.mjs http://localhost:4319/ <out dir> [shot ...]
```

Add your page's shots to `SHOTS` there (route, width, seeded stores, an action), take the
same states in your test with `picture` (tall windows give whole pages), and add your page's
table to `PARITY.md`: every element, control, state and behaviour of the `.tsx`, with
match / fixed / differs and why.

## Testing (`tests/app.rs`)

`start()` opens the real app on the headless host with a fake `MediaHost` and a clock the
test sets (`r.clock`); `finish_onboarding`, `press`, `shows`, `wait` (real time and the
headless clock together, for audio callbacks), `clean` (the accessibility audit) and
`picture` (written when `APP_SHOTS` is set) are there to reuse. Add a test for your page
that walks its main flow, and add its route to `every_page_passes_the_audit_wide_and_narrow`
(it already lists every route).
