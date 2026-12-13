# Changelog — GuitarRemedy

All notable changes, grounded in `git log` (repo created 2026-08-21, `e8e497d`).
Version: `remedyui/Cargo.toml` (the 0.3.x web app: `package.json` and `src-tauri/`).

## [2.0.1] — 2026-12-13

- Your tabs in the Library show when they were saved on your own clock, not in UTC.
- In Song → tabs, the scale map names the scale in your language and the key in the note names you chose (letters, solfège or German).
- The metronome's beat lights always match the meter you hear.
- The streak, this week's practice in the journal and the lessons due for review now update at midnight while the app stays open.
- A running practice timer writes your journal far less often, and the journal is safely on disk before it replaces the old copy.

Existing installations update in place and keep their progress, journal, tabs and settings.

## [2.0.0] — 2026-12-08

The app can now listen to you play, and the built-in tunes are the real tunes.

### Let me hear you play

- **In a lesson or under a built-in tab**, press Start listening and play one note at a time. The app follows you and says what it heard: a note that rang clear, one that stopped too soon, a string that gave no note, or a different note and which way to move.
- **Chords are checked string by string**, the way a teacher checks them, so a muted or buzzing string shows up.
- **One thing to work on.** After a run it gives a count and one thing to change, not a list.
- **Hear it first** plays the notes for you. **Skip this note** moves on.
- It is optional. The microphone is on only while it listens, nothing is recorded, and nothing leaves your device. The self-check stays your own answer: the app listens, it does not grade.
- Rhythm is not judged, only the notes.
- Studies meant to ring together (arpeggios, rolls, Travis picking) are not listened to: the ear follows one note at a time.

### The music is right

- **The song tabs were not the tunes they named.** They are now: 23 melodies written out note by note, each in first position: Twinkle Twinkle, Ode to Joy, Yankee Doodle, Amazing Grace, Greensleeves, Aura Lee, Oh! Susanna, When the Saints, Silent Night, Jingle Bells, Joy to the World, Auld Lang Syne, Mary Had a Little Lamb, Row Row Row Your Boat, Frère Jacques, London Bridge, Happy Birthday, the Minuet in G, Für Elise, the Canon in D, Brahms' Lullaby, Red River Valley and Drunken Sailor.
- **33 tunes were removed** because no checked melody was ready for them. They will come back one at a time as they are transcribed. Seven studies whose notes did not match their titles, or that a tab cannot show properly (natural harmonics, drop D), were removed as well.
- **The tuner no longer reads some notes an octave low.** A clean G, D, high E or A could show as the string an octave below.
- Study riffs now match their titles (the A minor arpeggio was an E major shape, the C bass walk started on G, and others). The blues shuffle is a real twelve-bar shuffle, and the 12-bar progression plays all twelve bars.
- Lesson pictures: an octave is called an octave, scales and chords are spelled from their root with flats where the degree is flat, a lesson in G no longer shows a C scale, chord pictures no longer appear for words that are not chords, and the E5 power chord picture matches the lesson.
- Chord names such as M7, maj9 and 13 are read as major and dominant chords, not minor.

### Fixes

- A streak shows 0 once a day has been missed, instead of the old number.
- Saving a self-check lower than "Ready to move on" takes an earlier completion back.
- "Check for updates" with no connection says so, and an update already offered stays offered.
- A damaged save file is kept aside instead of being written over, and a failed save is tried again.
- Importing a tab file in the Library never replaces a tab you already have.
- Deleting one of Your tabs asks for a second press.
- A new page opens at its top. Changing a metronome setting while it clicks does not count in again.

### Under the hood

- GuitarRemedy now builds with RemedyUI 3.0.1. From this version on, the app refuses an update that is older than itself or was not signed for its own version.

Existing 1.0 installations update in place and keep their progress, journal, tabs and settings.

Why the app teaches the way it does, and where the evidence stops: TEACHING-EVIDENCE.md.

## [1.0.2] — 2026-12-03

- Resumes an interrupted transfer of 0.3.x profiles, progress, practice journals, tabs, and tuner settings.
- Keeps cancelled or superseded song reads from replacing the current conversion.
- Adds automated coverage for the native app to CI.

## [1.0.1] — 2026-11-29

- Updated the native app to RemedyUI 1.3.1.

## [1.0.0] — 2026-11-29

- GuitarRemedy is now a native app (`remedyui/`): the same lessons, library, practice room, tuner, metronome, song import and tab editor, in all eleven languages, without a browser engine. The native app's version lives in `remedyui/Cargo.toml`.
- Your profile, lesson progress, practice journal, saved tabs and tuner settings carry over from 0.3.x on Windows the first time 1.0 starts.
- Cancelling a song conversion now stops it at once.
- Updates are offered and install only when you press Install; never over a running timer, sound, microphone, conversion or unsaved tab.

## [0.3.1] — 2026-11-15

- Added an About section with version info.

## [0.3.0] — 2026-11-15

- Now available in Spanish, French, German, Portuguese (Brazil), Italian, Russian, Polish, Japanese, Korean and Chinese (Simplified). Apps use your system language by default; change it any time in Settings → Language.
- Lesson progress, notes, reviews, and saved tabs carry over unchanged.

## [0.2.2] — 2026-11-14

- Number fields (BPM, A4, custom tuning, tab-editor tempo, fret, and timing) accept typed values instead of snapping to the limit after the first digit.
- Changing the tuner's A4 no longer restarts the microphone on every keystroke; A4 accepts the full 400–480 Hz range.
- The tuner releases the microphone if it cannot start, keeps a steadier reading, and quiet-room calibration listens to a full second of the room.
- Editing a note's start beat or string in the tab editor keeps that note selected.
- The metronome and tab player return to idle when another player takes over the audio, instead of showing a stale Stop button.
- Older or hand-made `.grtab.json` files import cleanly instead of breaking the Library.
- If the device cannot save Your tabs (storage full or blocked), the app now says so and suggests exporting a copy.
- Exports (`.grtab.json`, MIDI, ASCII tab) download reliably in more browsers and the Android app.
- Security updates for the Android app runtime and the desktop app's secure connections (used for update checks).

## [0.2.1] — 2026-09-26

- One instruction at a time, with previous/next controls and a saved place in every lesson.
- Handwritten steps for the first 14 lessons, a counted strumming grid, and definitions of unfamiliar guitar terms.
- Shorter lesson pages: the goal and practice come first; longer sessions, theory, and path navigation are optional.
- Correct Am-to-E finger placement and explicit E5/G5/A5 power-chord positions; remove stale generated instructions.
- Clearer self-check guidance and keyboard focus that follows the active step.
- Repair Android CI setup by requesting the supported platform-tools package.

## [0.2.0] — 2026-09-26

- Concrete first-week demonstrations, listening cues, and smaller practice steps when a skill is difficult.
- A practice-and-feedback loop throughout the 365-day path, with recall prompts and self-assessed readiness.
- Save practice without claiming mastery; complete a lesson when its target is repeatable, then explicitly continue.
- Local lesson checkboxes, current segment, notes, and review dates survive navigation and restarts. Home shows due reviews.
- Full theory explanations, accurate session timing, completion-based progress, and robust lesson URLs.
- Home-page polish, accessible navigation and controls, reduced-motion support, and cancellable tuner startup.
- Practice dates use the local calendar; version bumps keep npm lockfile metadata in sync.

## [0.1.2] — 2026-08-25

Release tag `v0.1.2` (`31d5d8b`).

- **Updater + Android sync** — publish releases for updater, Android version sync, mic + icons ship
- **Android mic fix** — WebView mic needs `MODIFY_AUDIO_SETTINGS` + plain-audio fallback (`6503095`)
- **Android permission** — request mic permission for tuner on Listen (`0b3cf80`)
- **CI icon fix** — icon script Node fallback so CI APK build works without Pillow (`012df16`)
- **Windows fixes** — audio unlock, Player default name, update feed errors, Dark Forest scrollbars (`0cddebb`)
- **CI** — Java 21 for Capacitor Android + Node 22 on Windows job (`dbc6ac8`, `d31898a`)

## [0.1.1] — 2026-08-25

Release tag `v0.1.1` (`38c7758`).

- **Release pipeline** — Windows updater + Android APK (`ffc635b`), local NSIS + debug APK packaging scripts (`3739b40`)

## [0.1.0] — 2026-08-21

Initial release, tag `v0.1.0`. The humble start: one repo, CI + release workflows (`e8e497d`).

- **365-day curriculum** — unique research-backed private lessons, reworked to kill repertoire stencil and Day-N chrome (`57a8962`, `3a2bae4`, `9fda964`, `8c33c07`, `43af59a`)
- **Convert / audio** — HPSS lead stems, Basic Pitch assist, full-band engine race, YIN fuse, onset snap, multipitch keep, lock-lead, articulations, A/B scrub (`e00d27d`, `4a8b08a`, `da7852f`, `4da5a8c`, `2e4ee29`, `46eaf81`)
- **Theory-verified lesson diagrams** — ASCII + Dark Forest chord charts for all 365 days, gated to taught content (`afd774d`, `dd90261`, `5b0bc75`, `65719f2`, `c983bf9`)
- **Wiki** — free MIT encyclopedia, 55 deep articles + reader UI (`68d361d`, `4fd3746`)
- **UI version honesty** — version shown from `package.json`, not hardcoded strings (`b3be0d7`)
- **Metronome + tuner**, beat-based tabs, brand app menu (`e809f23`)
- **Android scaffold** — Capacitor 8 (`e00d27d`), mic + icons ship in 0.1.2

### Honest note on the "0.31.x" thread

The app's own versioning is `0.1.x` (see tags `v0.1.0` → `v0.1.2`). The `0.31.0 → 0.31.2` version gap lives in the **AhmiDarrow-Website** welcome copy, not in GuitarRemedy — that is a separate project and its own open thread. No hardcoded versions remain in GuitarRemedy UI (`b3be0d7`).

---

## How to bump

```bash
npm run version:bump -- 0.1.3
# bumps package.json, tauri.conf.json, Cargo.toml, android build.gradle
git commit -am "release: bump GuitarRemedy to 0.1.3"
git tag v0.1.3 && git push origin v0.1.3
```
