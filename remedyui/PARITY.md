# Parity with the web app

The shipped React app (`src/` at the repo root) is the specification. Each table lists what the
`.tsx` has (read from the code, not only the screenshots) and where the port stands:
**match**, **fixed** (differed in the first build, corrected after the side-by-side look) or
**differs** (with why). Pictures: the port's `gr-*.png` come from `tests/app.rs` with
`APP_SHOTS`, the web app's `web-*.png` from `tools/capture-web.mjs` (Edge, same widths
1280 and 360, same seeded stores, whole pages).

Engine limits that show on every screen are listed once at the end.

## Frame (`App.tsx`, `AppShell.tsx`)

| Element / behaviour | Status | Notes |
|---|---|---|
| Routes `/`, `/learn`, `/learn/:day`, `/library`, `/practice`, `/upload`, `/wiki`, `/wiki/:slug`, `/profile`, `/about`; anything else → `/` (replace) | match | `pages::page`; test `navigation_routes_menu_and_languages` |
| Route state (`location.state.tool`) | match | router entry state `tool=…`, `cx.route_tool()` |
| Query `?item=`, `?mine=1` | match | `route.query` |
| Back / forward | match | engine router: Alt+←/→, mouse back/forward, Android back |
| Side rail at `md` (≥ 768 px), 240 px, logo menu on top | match | |
| Rail links Home, Learn, Library, Practice, Upload, Wiki, You, About, current one highlighted (`end` for Home) | match | `nav_item`, selected + `aria-current=page` |
| Streak card at the rail's foot: flame, "{n} day streak" (plural), name or "Player" | match | star icon (no flame in the engine set) |
| Narrow: sticky header with logo menu and streak count | match | |
| Narrow: bottom bar Home, Learn, Library, Practice, Upload, You (icon over label) | match | labels truncate in long languages instead of overflowing |
| "Skip to content" link | differs | not built: the engine moves focus into the page itself; a keyboard user reaches the page after the rail's 9 stops |
| `main` landmark, `Main navigation` / `Mobile navigation` labels | match | labels follow a language switch live (fixed) |
| Page area max 1152 px, padding 20/16 (32 on md) | differs | one padding for both sizes |
| Language switch re-renders everything | match | pages rebuild, frame text is reactive |
| `<html lang>` follows the locale | match | `App::set_locale` (also picks CJK fonts and number formats) |
| A4 from Profile applied to playback | match | |
| Audio unlock on first gesture | n/a | native output needs none |

## Logo menu (`AppMenu.tsx`)

| Element / behaviour | Status | Notes |
|---|---|---|
| Button: mark, "Guitar" + mint "Remedy", chevron, "Menu · practice · learn"; label "Open app menu", `aria-expanded`, has-popup | match | logo text was a wrapping heading (fixed) |
| Groups Practice (Fretboard, Metronome, Tuner with tool state), Learn (Lessons, Library, Wiki), Create (Song → tabs), You (You, About), each with hint | match | |
| "Check for updates" link → About | match | About now holds the update section |
| Closes on outside press, Escape, choosing | match | engine popover; kept inside the window |
| Menu items plain rows with an icon tile | fixed | first build showed bordered buttons |
| `role=menu` / `menuitem` | differs | a labelled group of buttons: the engine's menu widget has no two-line items with hints |

## Onboarding (`Onboarding.tsx`)

| Element / behaviour | Status | Notes |
|---|---|---|
| Shown over everything until `onboarded`; modal dialog | match | Escape does not close it, as on the web |
| Step 1: icon, "Welcome to GuitarRemedy", text, three points, "Get started" | match | |
| Step 2: "Quick setup", "Saved on this device only.", language picker (live switch), name (default "Player"), left-handed check with hint, "Make practice fit your day", preferences, note, Back / Start learning | match | |
| Finish: `completeOnboarding(name.trim() || 'Player', lefty)` | match | |
| Preferences in three columns | fixed | stacked in the first build |
| Name field autofocus | differs | the dialog focuses its first control (the language) |
| Gradient icon tile, blurred backdrop | differs | engine: flat tile, dim scrim (no backdrop blur behind a modal) |

## Practice timer (`PracticeTimer.tsx`)

| Element / behaviour | Status | Notes |
|---|---|---|
| Under the page on every route, sticky above the bottom bar | match | |
| State line Paused / Time target reached · finish when ready / Focused practice; title; MM:SS with "{m} minutes {s} seconds" label | match | |
| Pause / Resume | match | |
| Ticks every second, banks time (`checkpoint`) | match | only while a timer is open |
| Pauses when the app is hidden / closed | match | `App::on_leave` |
| "Finish & save practice": note (textarea, 500 chars), Save (disabled under a minute, then journal entry + streak), Discard, hint under a minute | match | |
| "Practice saved to your journal." with Dismiss | match | |
| A restored timer is paused | match | core |

## Daily plan (`PracticePlan.tsx`: `PracticePlan`, `PracticePreferences`)

| Element / behaviour | Status | Notes |
|---|---|---|
| Eyebrow, "Your {n}-minute practice", text, target icon | match | target icon omitted (no such glyph) |
| "Adjust my practice plan" disclosure with daily time / days / focus | match | |
| Three steps (Prepare, Learn, Make music): kind, minutes, title, detail, Start button (disabled while a timer is open), "Open without timer" | match | titles translated as `practicePlan.ts` builds them |
| Start: timer with the shown title, then navigate (tuner tool for the warm-up) | match | |
| Three columns on `lg` | fixed | stacked in the first build |
| "A practice timer is already open…" | match | |
| "See your practice journal" → Profile, journal in view | match | route state `focus=practice-journal` instead of `#practice-journal` |

## Practice journal (`PracticeJournal`)

| Element / behaviour | Status | Notes |
|---|---|---|
| Eyebrow, "{n} minutes in the last 7 days", goal-days line | match | |
| Seven days: short weekday, minutes, "min", goal days marked | match | weekday names from the engine's CLDR data (`Mon` / `Mo`) |
| "Practice goals" disclosure | match | |
| Empty: text + "Start from your daily plan." | match | |
| Up to 10 entries: title, date · minutes, note, Delete named "Delete practice entry: {title} on {date}" | match | |

## Review queue (`ReviewQueue` in `LessonCoach.tsx`)

| Element / behaviour | Status | Notes |
|---|---|---|
| Hidden with nothing due; eyebrow with count, heading, text, up to 3 "Review day {day}" + lesson title → `/learn/:day` | match | |

## Home (`HomePage.tsx`)

| Element / behaviour | Status | Notes |
|---|---|---|
| Hero: forest picture, app name eyebrow, "Welcome back, {name}", streak-dependent heading, text | fixed | the picture collapsed the hero in the first build; now behind the words |
| Hero buttons "Day {day}: {title}" → lesson, "Tune up first" → tuner, "Song → tabs" | match | the long one wraps on phones |
| Hero gradient over the picture, glow blobs | differs | picture at 40 % opacity; no gradient overlay |
| Plan, review queue | match | |
| Stats Streak "{n}d", Path day, Completed, Progress "{n}%" (uppercase captions) | match | icons in the stat corners omitted |
| Path bar "365-day path · {phase}", " · last practice {date}", %, progress bar named "Lesson path progress" | match | dates: engine's medium date ("Nov 28, 2026"; `de`: "28.11.2026" where the web writes "28. Nov. 2026") |
| Up next card: Day, title, "{phase} · ~{n} min", theory (4 lines), 3 goals, Open lesson | match | |
| From the library: subtitle by favorites (plural), See all, 3 picks (favorites first, then scales/riffs/songs) with "{kind} · {skill}[ · favorite]" | match | |
| "Your tabs ({n})" → `/library?mine=1`, "Break down a song" | match | |
| Jump in: 7 tiles in 2 / 3 / 4 columns | fixed | one column on phones in the first build |
| `hydrate()` of Your tabs | match | loaded at start |

## Profile (`ProfilePage.tsx`)

| Element / behaviour | Status | Notes |
|---|---|---|
| Hero: "You", name, text, "{name} · v{version} · local-first" | match | version is the Cargo version |
| Hero brand picture on the right | differs | left out to keep the hero readable at 360 px |
| Stats Streak, Day, Done, Path | match | |
| Journal (above the path, as on the web) | match | |
| Path card: "{done} of {total} lessons · {phase}[ · last practice {date}]", %, bar, up-next box with Open lesson, favorites count, saved tabs link | match | |
| Shortcuts: 6 tiles with tool state | fixed | 2 columns on phones, 3 wide |
| Player: language, note names (with hint), display name (`setDisplayName` on every change; empty → "Player") | match | |
| Fretboard & play-along: left-handed, tuning select with "Active: …", custom MIDI fields (28–88, low E → high e) when custom, A4 400–480, show degrees, default BPM 30–300, Open tuner / metronome | match | number fields commit only valid values, like `NumberInput` |
| Number field captions visible | fixed | were accessible names only |
| Song → tabs summary with bold "MIDI / MusicXML", buttons | differs | the lead words are not bold (one text run) |
| About card: icon, "About GuitarRemedy", hello + text, Wiki / About | match | |

## Shared widgets

| Widget | Element / behaviour | Status | Notes |
|---|---|---|---|
| TabView | title, speed 25–150 % (disabled while playing), Play/Stop (named Play tab / Stop playback), Reset | match | |
| | phrase: first / last hit (bounded by each other), Repeat phrase, Count in, Whole tab, "{bpm} BPM · Pass n / Ready · repeats until stopped", error alert | match | |
| | hits grouped by onset, numbered; outside the phrase faint; lit hit follows the audio clock and scrolls into view; low-confidence notes in the danger colour; tooltips "conf … · art …" | match | engine tab staff (`tab_staff_view`) |
| | count-in clicks on the tab synth, phrase scheduling, repeat with 0.1 s lead, stop on: another owner, app hidden, parent token, removal | match | test `the_audio_session_has_one_owner` |
| | string names e B G D A E | differs | the engine names strings from the tuning (Drop D shows D) |
| | articulation letters b / h / p / `/` | differs | engine draws technique marks (arcs, slides, bends) |
| Fretboard | 15 frets, scale notes as degrees or names in the chosen spelling, roots apart, lefty mirror, tuning from Profile, box shading and dimming, play-along rings and dimming, tap plays (in-scale only), label "{note} {scale} fretboard", caption | match | engine `fretboard` |
| | dot glow, 125 % scale-up of the sounding notes | differs | rings instead (engine) |
| ScalePicker | 12 roots in the chosen spelling, scales by Pentatonic / Diatonic / Modes / Other, current marked | match | |
| LanguagePicker, NoteSpellingPicker | match | |

## Engine limits (not changed here)

- No display font (Orbitron / Space Grotesk): the engine's Remedy Sans is used throughout.
- No gradients or glows on buttons and cards; the web's mint gradient primary buttons are flat mint.
- Native selects are the engine's centred dropdown, not left-aligned like the web's.
- Icon set lacks guitar, book, library, flame, gauge and scroll glyphs; nearest ones are used.
- No sticky element inside a scroll view by CSS: the practice timer sits outside the scroller
  (same effect).
- Date formatting comes from CLDR medium dates, not `Intl` with `month: 'short'`.
