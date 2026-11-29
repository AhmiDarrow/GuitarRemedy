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

## Upload (`UploadPage.tsx`)

Pictures: `gr-upload-{page,result,editor}-{en,de}-{1280,360}.png`, `gr-upload-busy-en-1280.png`
beside `web-upload-*.png` (the result and editor shots convert `tests/fixtures/upload/riff.mid`).

| Element / behaviour | Status | Notes |
|---|---|---|
| Hero: grove picture at 30 %, bottom-up gradient, "Upload" eyebrow, "Song → tabs", paragraph with mint bold "MP3 / WAV" and the three step names in text colour | match | rich text runs; engine gradient layer |
| Pipeline card: "Converter pipeline", three steps (number / spinner while current / ✓ done, mint border and tint when done), 3 columns on `sm`, stacked on phones | match | |
| Tip with bold "Auto stem" and "pitch-engine race" | match | music icon for the guitar glyph |
| Tempo override 0–300 (0 = detect), Analyze first 0–600 (default 90), stem / voices / swing / fret position selects with hints, 3 per row, all disabled while busy | match | |
| Tempo override empty with placeholder "Auto-detect" | differs | the engine's number field has no placeholder; it shows 0, which the hint explains |
| Drop zone: dashed card, upload icon, "Drop audio here to convert", formats line with the mint list, "Choose audio or MIDI" | match | the button opens the native open dialog (filters "Audio & tabs", "Audio", "MIDI / MusicXML / GP" from `desktop.ts`) |
| Drag a file onto the zone | match | engine drop target (desktop); test drops a real file |
| While converting: "Converting…" with spinner, status line (mono, mint, `role=status`, polite) | match | |
| Progress bar while converting | fixed | the web tracked `progressPct` but never drew it; the port shows it |
| Cancel while converting | fixed | new (the web had none): decoding stops at once, the result is dropped; the core's pitch pass has no stop point, so its thread finishes in the background (see engine gaps) |
| Conversion off the UI thread, `"conversion"` held so an update never restarts over it, released when done, cancelled or the page is left | match | `cx.hold`; test `audio_converts_through_the_platform_decoder_and_cancels` |
| Routing: `.mid/.midi`, `.xml/.musicxml`, Guitar Pro (`.gp*`, `.gpif`), audio by extension, else a MIDI try, else "Unknown format" | match | `guitar_core::breakdown::breakdown_file` with the audio service's decoder |
| `.mxl` | fixed | the web advertised it but routed it to "Unknown format"; now the core's `parse_mxl` → MusicXML path |
| `.grtab` / `.grtab.json` | fixed | the web advertised it but showed "Unknown format"; now read as a Your tabs export (key and plan from its MIDI, its own frets kept, saved under its own id); a broken one says "Not a valid .grtab.json file." |
| Tuning from Profile and the fret position preference drive fretting; A4 from Profile for audio | match | `ImportSettings` |
| Per-stem drafts for audio (score, notes), note about kept source bytes | match | drafts made from the already decoded audio (the web decoded twice) |
| Result card: sparkle tile, title, key · meter · ranking (muted "sort only" part) · kind · editable · ♩ · detected · seconds analysed | match | |
| MIDI (with tooltip), Export .grtab, ASCII tab | match | native save dialogs instead of browser downloads |
| Export buttons beside the title on wide windows | differs | the web wraps them under the title at 1280; same order and look |
| Saved banner: "Saved to Your tabs · {title}", Open in Library (`/library?mine=1`), Save copy; persist error as an alert instead | match | |
| Warnings "⚠ …", "What Remedy did", "Practice plan" (numbered), two columns on `md` | match | |
| Auto-save (never placeholders or empty results), streak counted | match | |
| Status after convert "{base} · saved to Your tabs", "Saved “{title}” to Your tabs", "Edits saved · …" / "Edits applied · …" | match | |
| Guitar tabs card: Edit tab / Close editor, Save to Your tabs, TabView or the editor | match | |
| Scale map — {root} {scale}, fretboard | match | scale name as the web shows it (untranslated) |
| Errors: alert card with icon | match | `role=alert` |

## Tab editor (`TabEditor.tsx`)

| Element / behaviour | Status | Notes |
|---|---|---|
| Header: pencil, "Edit tab · {title}", Tempo 30–300, Position (Auto / Open / Mid → re-fret), Note, Clean up, Lock lead, Weak notes, Best bars (tooltips), Cancel, Save edits (primary; tools and Save disabled with no notes) | match | icons: note, star, music, minus, list (no pencil, sparkles, crosshair, filter glyphs) |
| Help line with mono marks and bold mint "Lock lead" / "Clean up" | match | |
| A/B original audio for audio uploads: player, Scrub to note (seek to the note's beat at the draft tempo, then play), "Source playing…" | match | engine `Player` instead of `<audio controls>`; holds `"source-audio"` while it sounds and pauses when the app is put away |
| Note table: #, Str, Fret (mint), Art, Beat, Dur, MIDI, Conf, delete "Delete note {n}"; rows tinted by confidence unless selected; click selects; 224 px tall, scrolls | match | engine `table` (keyboard rows, selection); the delete column is headed "Delete" (the web's was blank, which the audit refuses) |
| "No notes — add one to start editing." | match | |
| Selected note: String (e/B/G/D/A/E with high/mid/low), Fret 0–24, Start beat ≥ 0 step 0.25, Duration ≥ 0.05 step 0.25, Articulation; "Select or add a note." | match | fields keep focus while typing; a re-sort keeps the note selected |
| Side panel 220 px on `lg`, under the table otherwise | match | |
| Preview TabView of the draft | match | |
| Unsaved draft holds updates (`"unsaved-tab"`); released on save, cancel, or leaving | match | test `the_tab_editor_edits_holds_and_saves` |

## About (`AboutPage.tsx`)

Pictures: `gr-upload-about-{en,de}-{1280,360}.png` beside `web-upload-about-*.png`.

| Element / behaviour | Status | Notes |
|---|---|---|
| Hero region "About GuitarRemedy": brand mark at the right (35 %), left-to-right shade, About eyebrow, name, hello (mint), blurb, "v{version} · {shell} · local-first", repo link, sign-off, five chips | match | shell: "Windows desktop" on Windows, "Android"/"Linux" elsewhere (no catalog key; proper names) |
| Connect: GitHub (primary), Repo, Releases, Patreon, Issues → system browser; error line when a link cannot open | match | `App::open_url`; GitHub/heart icons absent (users / star) |
| Updates | match | `update::section` (automatic install setting added there) |
| How song → tabs works: bold leads, two paragraphs, note, Upload a song, Your tabs | match | |
| In the app: Lessons, Wiki, Practice, You in two columns | match | |
| Footer line | match | |
| `max-w-xl` column | match | 576 px |

## Carry-over from 0.3.x (`src/legacy.rs`)

| What 0.3.x kept (localStorage key) | Carried | Checks |
|---|---|---|
| Profile, progress, favorites, streak, settings (`guitar-remedy-v1`) | yes | `AppState::from_saved` |
| Lesson notes, self-checks, reviews (`guitar-remedy-lessons-v1`) | yes | `LessonState::from_saved` |
| Practice goal and journal (`guitar-remedy-practice-v1`) | yes | `PracticeState::from_saved` (a running timer comes back paused) |
| Your tabs (`guitarremedy.userTabs.v1`) | yes | `UserTabsStore::from_saved` (unreadable tabs left out) |
| Tuner settings (`guitar-remedy-tuner-v1`) | yes | no core store yet: each field kept only as `tunerStore.ts`'s setters would take it |

Once, on a first launch with none of these files; Windows WebView2 profile and Android
`app_webview`; newest record per key, the shipped origins first; old files never written.

## Engine limits (not changed here)

- No display font (Orbitron / Space Grotesk): the engine's Remedy Sans is used throughout.
- No gradients or glows on buttons and cards; the web's mint gradient primary buttons are flat mint.
- Native selects are the engine's centred dropdown, not left-aligned like the web's.
- Icon set lacks guitar, book, library, flame, gauge and scroll glyphs; nearest ones are used.
- No sticky element inside a scroll view by CSS: the practice timer sits outside the scroller
  (same effect).
- Date formatting comes from CLDR medium dates, not `Intl` with `month: 'short'`.
