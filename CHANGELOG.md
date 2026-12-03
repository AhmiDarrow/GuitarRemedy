# Changelog — GuitarRemedy

All notable changes, grounded in `git log` (repo created 2026-08-21, `e8e497d`).
On-disk version source of truth: `package.json` · `src-tauri/tauri.conf.json` · `src-tauri/Cargo.toml` (+ lockfiles; all synced by `node scripts/bump-version.mjs`).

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
- Updates install silently in the background, never over a running timer, sound, microphone, conversion or unsaved tab.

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
