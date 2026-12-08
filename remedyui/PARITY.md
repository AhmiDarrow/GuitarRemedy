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
| Across pages: leaving one stops its sound and microphone and lets go of what it held; the next takes the audio session; Home's links carry their route state | match | tests `pages_hand_over_sound_microphone_and_route_state` and `every_route_in_every_language_passes_the_audit` (every route and the editor, 11 languages, 1280 and 360 px, long name, open timer) |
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
| Hero gradient over the picture (ink → 88 % → 35 %), heading `text-3xl md:text-4xl` within `max-w-xl`, text `max-w-lg`, 250 px tall | fixed | the first build laid the words over the brightest part of the art; now the web's left-to-right shade and widths. The two glow blobs are left out |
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

## Learn (`LearnPage.tsx`)

Pictures `gr-learn-learn-*` beside `web-learn-learn-*` (days 1 saved, 3, 3 with every disclosure open, 9 at step 3, 11, 14; en 1280/360, day 3 also de). Tests: `tests/learn_wiki.rs` (the six cases of `LearnPage.test.tsx` and more).

| Element / behaviour | Status | Notes |
|---|---|---|
| `/learn` → `/learn/{currentDay}`; `Number(param)` floored, 1–365, NaN → 1; replace | match | `day_of`; `0x10`-style numbers read as NaN (shortcut, noted in code) |
| Header: "Your guitar path", "Let’s play.", "Lesson {day} of 365 · …", previous / next (named, disabled at 1 / 365), sets current day | match | |
| Phase pill, "Completed · practice again anytime" with check, title, bold mint "Your goal: " + mastery | match | |
| Diagrams card: "Your guitar map", subtitle, legend; grid 1 / 2 / 3 columns by count and width | match | |
| Chord chart: high e at the left, ○ / ×, nut from fret 1, "{n}fr", window 4–6 rows, digit labels, R on roots (lime), string names e B G D A E | match | engine `chord_diagram` mirrored; dots in the accent, roots in the theme's warn (lime) |
| Power chord / interval charts | fixed | the web draws them in a six-column grid with only two cells: E5 lands on the e/B columns, the interval's two notes on one string become two columns. The port draws E5 on A/D with the other strings ×, and the interval on a short neck (`R` on the open root, the fifth at its fret) |
| Scale tones: shared fretboard, degrees, not interactive, scrolls sideways | match | |
| Figure card with title and right-aligned caption | match | no drop shadow (engine limit) |
| "Lesson materials" disclosure (open on days 12, 16), text, links "{kind} · Open in library" → `/library?item=` | match | |
| Self-check before the full session; every disclosure closed by default | match | test `optional_reading_starts_closed_…` |
| Full session: summary with minutes, text, section buttons (pressed state), section panel: heading, coach, check boxes saved per `id-i` (muted when ticked), tip, Previous / Next section, last one "Return to self-check" | match | the web's "Return to self-check" is an anchor; the port scrolls to the heading and focuses it |
| "Understand the idea": theory, mint headings, goals, common mistakes | match | |
| Progress disclosure: "{n} completed", "{phase}: {done} of {total} complete", "Phase completion" bar, phase buttons → start day, nearby lessons (current marked, "· Completed") | match | |
| Language switch keeps a chosen rating | differs | the page rebuilds on a language switch, so an unsaved rating clears (the web keeps component state) |

## Lesson coach and self-check (`LessonCoach.tsx`)

| Element / behaviour | Status | Notes |
|---|---|---|
| "Start here", "One step at a time.", "Tune up first" → tuner, text | match | |
| Step panel: "Step n of m", numbered dots (`aria-current=step`), title, instruction, Previous / Next step; last "Try the self-check" | match | |
| Step heading takes focus when the step changes (not on first show) | match | `focus_target` heading; test checks focus |
| Day 9, step ≥ 3: count / strum table named "Strum pattern: …" and its key | match | |
| What to listen for, text; "Stuck? Make it smaller" / "Hide smaller step" (expanded) shows the rescue as status; Open metronome; Jump to self-check | match | |
| "What do these words mean?" term list | match | |
| Previous lesson recall: text, Reveal / Hide recall target (expanded), mastery + "Revisit lesson" link | match | inline link in the sentence |
| Help and recall reset on another day | match | page rebuilt per day |
| Self-check: eyebrow, heading (anchor target), mastery, text, "How did it feel?" three radios with detail (3 columns from `sm`) | match | radios are separate tab stops (no arrow-key roving as native radios have) |
| Rating detail text muted | differs | body ink: the muted ink fails 4.5:1 on a hovered / chosen tile (audit) |
| Note textarea, 500 chars, placeholder, saved as you type, label "(optional · saved as you type)" | match | |
| Save: disabled without a rating or once saved; "Save practice" / "Save & complete lesson" / "Practice saved"; assess + streak; ready completes (current day +1) without leaving the page | match | |
| "Continue to day n" when completed | match | |
| Saved status: rescue / steady / ready words + "Practice logged. Review scheduled for {date}." | match | date via `day_stamp` |
| "Last check: {title} · Next review: {date}" while not just saved | match | |

## Wiki (`WikiPage.tsx`)

Pictures `gr-learn-wiki-*` and `gr-learn-wiki-article-*` (major-scale) beside `web-learn-wiki-*`, en and de, 1280 and 360.

| Element / behaviour | Status | Notes |
|---|---|---|
| Hero: forest picture, "Free encyclopedia", "{app} Wiki", text, "{n} articles · {m} chapters · free forever" | match | picture at 30 % with no gradient overlay (engine), so it reads brighter; book / library icons are file / folder |
| Search field "Search wiki" with placeholder, live | match | |
| Search over English text + tags and the article in the chosen language | match | the core's `search_wiki` lacks the translated part; the page has its own `search` |
| Chips "All chapters" + chapters, chosen one marked | match | selected state on the chip |
| Chapter cards (only with no query and all chapters), 1 / 2 / 3 columns, count | match | |
| Count line "{n} articles[ matching “q” / in {chapter}]", list cards: title, chapter, 2-line summary, "Read →" | match | |
| Nothing found text | match | |
| `/wiki/:slug` by id or title slug; unknown → the home list | match | |
| Article: "Encyclopedia home", hero with brand mark strip, chapter, title, summary, tags | match | |
| "On this page" when more than two sections, numbered, two columns from `sm`; scrolls to the section | match | the port also focuses the heading |
| Body: `##` (mint, rule above all but first), `###`, paragraphs, lists (mint markers), tables (head row, first column bold, striped, scroll), code blocks, inline `code` / **bold** | match | `guitar_core::wiki_markdown`; marker wrapped under the number in the first build (fixed); table columns squeezed words mid-word (fixed: min/max content) |
| "Keep reading": six related by chapter / tags / title score | match | `wiki::related` (the core's `related_wiki` is the other, plainer function) |
| Previous / next in the chapter; next stays right with no previous | match | |
| Footer with Learn / Practice / Library links | match | inline links |
| Display font, bigger heading sizes | differs | the web's heading sizes; the face is the Font setting's (see Type) |

## Type (`index.html`, `src/index.css`)

| Element | Status | Notes |
|---|---|---|
| Typefaces: the web loads Space Grotesk, Orbitron and JetBrains Mono from Google Fonts | differs | by the owner's decision the port draws in Remedy's own faces, as Remedy's other apps do: a Font setting on Profile (beside the language) offers Remedy Sans UI (default, headings included), Remedy Sans, Ahmi Print and Ahmi Pixel, all bundled by the engine; fixed-width text (tab grid, timers, fret numbers) is Ahmi Print; letters a face lacks come from Remedy Sans UI. The choice applies to every window at once, is kept in the data folder (`guitarremedy-font.json`), survives a language switch; its label and hint are the port's own (`src/fonts.rs`, 11 languages), not in the web catalogs. Tests: `every_font_choice_resolves_to_the_bundled_faces` (the face and weight actually drawn), `the_font_setting_applies_live_and_is_kept`, `every_route_in_every_font_passes_the_audit` (en, de, ja, ru at 1280 and 360) |
| Heading roles: h1, card titles and figure captions bold or semibold at the web's sizes; h3 / h4 such as plan step titles, "One step at a time.", "Try it on your own.", "Nearby lessons" and the journal heading semibold at the body's size class | fixed | sheet rules per level; `view::type_role` gives each heading the web's size and weight |
| Plan step kind and minutes ("1. Prepare", "4 min") and the open-timer notice in mint; disclosure summaries 0.9rem medium | fixed | |
| Sizes: body `text-sm` 14, help `text-xs` 12, h1 `text-3xl` 30 (Home 36 from `md`), card titles `text-xl` 20 bold, h3 16 semibold, section labels `0.7rem` 600 with 0.14em tracking | fixed | `lib.rs` `theme()` and `sheet()`, `view::eyebrow` |
| Primary buttons: `linear-gradient(135deg, #8affc8, #5dffb0 55%, #2dd4a8)` | fixed | gradient layer over the accent; no drop shadow |
| Buttons `.btn-secondary` / `.btn-primary`: 0.65rem 1rem padding, 0.9rem semibold labels, 0.9rem corners | fixed | `sheet()` rules for `button` and `button_label` |
| Scale picker "Root", "Scale / mode" and its group names as mint section labels (`section-title`) | fixed | were headings in the first build |

## Shared widgets

| Widget | Element / behaviour | Status | Notes |
|---|---|---|---|
| TabView | title, speed 25–150 % (disabled while playing), Play/Stop (named Play tab / Stop playback), Reset | match | |
| | phrase: first / last hit (bounded by each other), Repeat phrase, Count in, Whole tab, "{bpm} BPM · Pass n / Ready · repeats until stopped", error alert | match | |
| | six-row monospace grid: string names, "—" where a string rests, hit numbers above (mint inside the phrase), the phrase bright and the rest at 30 %, the sounding hit lit in mint and scrolled to a third when it nears an edge, low-confidence notes in the danger colour, tooltips "conf … · art …" | fixed | first build used the engine's tab staff (a drawn staff, technique arcs, half the height); now the web's grid drawn in elements. The grid is one focusable `Grid` named by the title: Left / Right / Home / End move along the hits and the value says the hit's notes (engine wording); the focused hit is outlined |
| | count-in clicks on the tab synth, phrase scheduling, repeat with 0.1 s lead, stop on: another owner, app hidden, parent token, removal | match | test `the_audio_session_has_one_owner` |
| | string names e B G D A E | match | fixed names whatever the tuning, as the web |
| | articulation letters b / h / p / `/` after the fret | match | |
| | header band (title, speed with gauge, %, Play, Reset) and phrase band (inline "First hit" / "Last hit" fields, checks, Whole tab, mint status line) over the grid; footer with the mint time-signature chip | fixed | first build stacked the fields with labels above; now inline as the web's `<label>` rows |
| Fretboard | 15 frets, scale notes as degrees or names in the chosen spelling, roots apart, lefty mirror, tuning from Profile, box shading and dimming, play-along rings and dimming, tap plays (in-scale only), label "{note} {scale} fretboard", caption | match | engine `fretboard` |
| | rows in the tuning's order as the web draws them (low E on top, heaviest; turned over for a left hand), 36 px (44 px from `md`), dots 28 / 32 px with glow (lime roots, mint notes), 125 % lime dot with white edge for sounding notes, wires, nut, inlays (3 5 7 9 15, double 12), box wash, `min-w-[720px]` scrolling sideways, open-string names on the left, fret numbers (marked frets mint, box lime), caption in mono | fixed | first build used the engine neck (fixed 20 px string gap, 16 px dots: half the web's height); now drawn as the web's rows in elements. Each fret is a button named as the web names it ("A fret 5", "… playing", "Empty fret 1"), in-scale ones focusable and played with Enter / Space or a tap |
| ScalePicker | 12 roots in the chosen spelling, scales by Pentatonic / Diatonic / Modes / Other, current marked | match | |
| LanguagePicker, NoteSpellingPicker | match | |

## Practice (`PracticePage.tsx`)

| Element / behaviour | Status | Notes |
|---|---|---|
| Eyebrow "Practice", "Practice room", "Metronome, chromatic tuner, and fretboard lab. Left-handed: {on/off} (Profile)." | match | follows Profile's hand live |
| Switch Both tools / Metronome / Tuner / Fretboard lab, current one tinted, wrapping on phones | fixed | first build used the engine segmented control, which ran to the window edge at 360 px; now wrapping buttons, tabs to assistive technology |
| Tool from route state `tool=metronome / tuner / fretboard / tools` | match | test `the_room_switches_tools_and_the_lab_plays_along` |
| Both tools: two columns on `lg`, one below; a single tool `max-w-xl` | match | |
| A tool left on screen keeps running (Both tools → Tuner keeps the microphone), one taken off stops | match | one region per tool, as React keeps or unmounts each |
| Lab: eyebrow, "{root} {scale}" heading, blurb by category (mode / pentatonic / diatonic / other) | match | root in letters as on the web; picker in the chosen spelling |
| Lab: "Degrees: …" and "Open (high→low): …" in mono at the side | match | wraps below the heading on phones |
| ScalePicker (12 roots, scales by group) | match | shared widget |
| Position box: All / Open / 3 / 5 / 7 / 9 / 12 with hints as tooltips, current marked, note under | match | |
| BPM (30–300, shared with Profile), Octaves 1 / 2, Degrees (Profile's), Up then down | match | gauge and arrow icons omitted (no glyphs) |
| Play scale / Stop (icon swaps), Defaults (A minor pentatonic, all frets, 1 octave, up then down) | match | |
| Play: records practice, plays at the profile BPM and A4, the neck rings and dims as notes sound | fixed | the web cleared `playing` as soon as the notes were scheduled, so its Stop and play-along never showed; the lab plays until the phrase ends |
| A change of root, scale, box or octaves mid-play hard-stops it; leaving stops it | match | |
| Lab stop gives the audio session back | fixed | the web kept the scale session until something else claimed it |
| Legend Root / Scale tone / Sounding swatches, "A4={a4} · Profile tuning · click any lit fret" | match | |
| Fretboard below the card, taps play in-scale notes | match | shared widget at the web's proportions |
| A playback error (no output device) | fixed | shown under the controls; the web let the promise reject silently |

## Metronome (`MetronomePanel.tsx`, `lib/metronome.ts`)

| Element / behaviour | Status | Notes |
|---|---|---|
| Eyebrow "Metronome", "Keep time" | match | |
| Defaults (named "Reset metronome to defaults", tooltip): stops, clears taps, `resetMetronomeDefaults` | match | |
| Start / Stop (primary while stopped, icon swaps) | match | |
| Beat lights: one per beat (2–8), the sounding one wider: lime on an accent, teal counting in, mint otherwise | match | drawn; no glow shadow |
| "Count-in" label while counting in | match | a status to assistive technology |
| BPM: Slower / number (named "Beats per minute") / Faster, slider 30–300 | match | the slider is named "BPM" (unnamed on the web) |
| Time 2/4–7/4, Subdivision Quarter / Eighth / Triplet / 16th, Accent 1, Count-in None / 1 bar / n bars, Tap tempo | match | |
| Start: records practice, clamps the settings as `start()` does, `metronomeOn` | match | |
| Clicks on the audio clock: count-in bars × beats × subdivision, then the loop; accent / beat / sub / count sounds | match | core `MetronomeClock`; test times the count-in on a real-time speaker (`the_metronome_counts_in_and_keeps_time`) |
| Settings changed while running restart it | match | |
| Another player takes the session: the panel shows stopped, `metronomeOn` off | match | |
| Leaving the page stops the click | match | also turns `metronomeOn` off (the web left it on) |
| Tap tempo: taps in the last 3 s, last 8, median gap → BPM | match | core `bpm_from_taps` |
| Start failure (no output) | fixed | shown in the panel; the web had no message |

## Tuner (`TunerPanel.tsx`, `lib/tuner.ts`, `store/tunerStore.ts`)

| Element / behaviour | Status | Notes |
|---|---|---|
| Own settings store (`guitar-remedy-tuner-v1`: A4, tuning, custom strings, steel strings, noise gate), clamped as the store clamps | match | `TunerPrefs` in the page, saved to the data folder under the same key |
| Eyebrow "Tuner", "Chromatic tuner", "{tuning} · A4={a4}" (custom: "Custom · {notes}" spelled), buttons beside the title, stacked on phones | differs | beside the title on wide windows; on phones (< 640 px) the buttons go in a row under it, since beside it a long title broke inside a word (German "Chromatisches") |
| Settings toggle (tooltip "Tuner-only settings (not Profile)") | match | |
| Quiet room / Sampling… (only while live, tooltip) | match | |
| Listen / Stop / Cancel request (tooltips) | match | Cancel request keeps the mic icon (text only on the web) |
| Settings box: "Tuner settings", "Standalone — …", Open-string tuning select, custom E A D G B e (28–88; 3 or 6 columns), A4 (Hz) 400–480, Steel strings, "noise {gate}" | match | |
| Error line, calibration note | match | |
| Arc gauge: track, gradient arc (opacity by confidence), ticks at ±10/20/40 and 0, level glow, needle (lime in tune), in-tune ring | match | drawn on a canvas; no blur glow on the needle; ring does not pulse |
| Note in large type (spelled), octave, cents "+1.2 ¢ · 110.0 Hz" coloured sharp/flat/in tune, status line | match | |
| Status texts: Press Listen to tune / Play a sustained note… / Stay quiet — sampling room… / In tune / Sharp — ease tension / Flat — tighten up | differs | 2.0.0 names the button: "Press Listen to tune" |
| Display cents ease toward the reading (0.22 a frame), in tune within 5 ¢ with a pitch or lock | match | 16 ms frame loop while listening or easing |
| Strobe: header "Strobe", idle / locked / phase ±n%, bands drifting with phase + cents, frozen in tune, named "Tuner strobe display" | match | wraps on two bands, so the pattern never jumps (the web wrapped on the width) |
| Meters Signal / Clarity / Lock 0–100 | match | |
| Cents history: last 72 readings, dashed centre, 280-wide drawing centred as the SVG is | match | |
| Open strings: caption, Chromatic, six strings (spelled, number), sounding string tinted, focused ringed, tap = focus toggle + reference at the tuner's A4, tooltip | match | focus is a checked state to assistive technology |
| Foot note, A4 tone (tooltip "Play concert A at {hz} Hz") | match | |
| Glow behind the card while live, breathing note, pulse on Stop | differs | engine: no blurred radial glow or keyframe animations here |
| Listen: microphone permission asked from the press, then the device opened raw at 48 kHz, windows into `LiveTuner` (8192, 4096 when locked) | match | `App::request_permission`, `audio::Mic`; test `the_tuner_locks_on_a_tone` locks on a synthetic 110 Hz tone |
| One request at a time; cancel while pending; a late answer after cancel or leaving opens nothing | match | test `the_microphone_request_is_cancelled_refused_or_released` (the three `TunerPanel.lifecycle` cases) |
| Refused permission / device errors through `formatMicPermissionError` | match | the engine's `Denied` / `NotFound` / `Device` errors read as `NotAllowedError` / `NotFoundError` / `NotReadableError` |
| Focus and noise gate reach the live session; A4, steel strings or tuning restart it | match | test `tuner_settings_are_its_own_and_restart_a_live_tuner` |
| Quiet room: one second of room audio → `calibrateNoiseFloor`, saved gate, "Quiet-room level set · {gate}" | match | ends with what it has after 3.5 s, as `collectSamples` does |
| Stops when the app is hidden, on leaving, and holds updates back while listening | match | `cx.left`, `on_removed`, `cx.hold("microphone")` |
| Reference tones at the tuner's A4 | fixed | the web also set the global playback A4 to the tuner's (`setPlaybackA4`), leaking it into scales and tabs until Profile changed |
| Records practice when the mic goes live | match | |

## Library (`LibraryPage.tsx`)

| Element / behaviour | Status | Notes |
|---|---|---|
| Header over the forest picture (25 %): "Library", "{saved} saved converts · {open} open items (…)" | match | no left-to-right gradient over the picture |
| Import .grtab (file dialog, `.json`), Convert song → `/upload` | match | |
| Import: "Not a valid .grtab.json file." / "Could not read that file." / `user-import-…` id, tags + imported + user, Your tabs, selected, "Imported "{title}" into Your tabs." | match | test `your_tabs_import_edit_export_and_delete` |
| Persist error alert (`PERSIST_ERROR`), else the last message | match | |
| Search (named "Search library"), Your tabs / Built-in (address `?mine=1`), Favorites | match | query and filters survive the address change, as the component's state does |
| Kind filter All / Scale / Chord / Riff / Song / Progression, skill All / Beginner / Intermediate / Advanced (built-in only), current one in mint text | fixed | first build filled the current filter |
| Search over English and the shown language's title, description and tab title | match | as `searchLibrary` |
| Your tabs first among built-ins for All or Song, favorites filter on them too | match | |
| Rows: title, "{kind} · {skill}[ · {key}]", current one tinted, favorite heart named "Add / Remove {title} to / from favorites" | match | star glyph (no heart in the engine set) |
| List at most 60 % of the window high, scrolling | match | |
| "No matches." | match | |
| 384 px list beside the item on `lg`, stacked below | match | |
| Deep link `?item=` / `?id=`: built-in shows among built-ins, a user tab among Your tabs and becomes active | match | |
| Active tab (import, save) becomes the item shown | match | |
| Item card: title, description; Play / Stop (named Play / Stop playback) for scales, chords, progressions | match | |
| Your tab buttons: Edit tab / Close editor, .grtab, ASCII, MIDI (tooltip), Delete | match | |
| Exports: a save dialog with the file's name | differs | the web downloads straight away; where the platform has no dialog the share sheet takes the file |
| Delete: "Removed from Your tabs." | match | |
| Fretboard preview: scales on their key, chords and progressions as their tones, play-along rings | fixed | the web's preview of a chord showed the major scale of its root (`fretboardNotes` used the scale id); the shared fretboard now draws the given tones |
| Theory play: scale (key, 1 octave, bpm or 80), chord (bpm or 90), progression (2 beats a chord), auto-clear after its length | match | |
| Switching items stops tabs and theory audio; leaving stops it | match | |
| Tab: Your tab's score, else the item's tab on Profile's tuning | match | shared TabView with the stop token |
| "Use Play to hear this … Switching items stops audio automatically." | match | |
| Empty: "No saved converts yet." + "Drop an MP3 to convert", or "Select an item" | match | |
| Saved convert description "… · {when}" | differs | the date as the app writes days, with the UTC hour and minute (the web's `toLocaleString`) |
| Edit tab opens the shared tab editor (below) on the tab's own tuning; unsaved edits hold updates back | match | `widgets::tab_editor`, `cx.hold("unsaved-tab")` while the draft differs |

Pictures: `gr-practice-*` / `web-practice-*` (tools, lab, metronome, tuner, library, mine; en and
de; 1280 and 360; editor en 1280), from `tests/practice_library.rs` and `capture-web.mjs`.
The web shots cannot show a live tuner (no microphone in the capture browser); the port's
`gr-practice-tuner-live-en-1280.png` shows it locked on 110 Hz.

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
| Cancel while converting | fixed | new (the web had none): decoding and the core's pitch work (pitch frames, Basic Pitch windows, stem drafts, `guitar_core::stop`) stop within moments, the result is dropped; leaving the page cancels the same way; test `a_stopped_conversion_ends_promptly` |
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

## Tab editor (`TabEditor.tsx`: Upload and Library)

One editor (`src/widgets/tab_editor.rs`) for both pages, as on the web.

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
| Fretting tuning: Profile's on Upload, the saved tab's own in Library | fixed | the web used whatever tuning the Upload page last set (standard otherwise) |
| A/B strip only with a source recording (audio uploads) | match | Library has none to pass, as on the web |
| Unsaved draft holds updates (`"unsaved-tab"`); released on save, cancel, or leaving | match | tests `the_tab_editor_edits_holds_and_saves`, `your_tabs_import_edit_export_and_delete`, `pages_hand_over_sound_microphone_and_route_state` |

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

- No glows on buttons and cards (the primary buttons have the web's mint gradient, without its shadow).
- Native selects are the engine's centred dropdown, not left-aligned like the web's.
- Icon set lacks guitar, book, library, flame, gauge and scroll glyphs; nearest ones are used.
- No sticky element inside a scroll view by CSS: the practice timer sits outside the scroller
  (same effect).
- Date formatting comes from CLDR medium dates, not `Intl` with `month: 'short'`.
- A grid track's min-content breaks a word letter by letter, so equal-width grids use
  `minmax(0, 1fr)` columns (`view::share`; with plain `1fr` a wide neck or a row of fields
  widened its column past a phone's window) and the lesson's count/strum grid uses
  max-content columns (it showed "Count" one letter per line).
