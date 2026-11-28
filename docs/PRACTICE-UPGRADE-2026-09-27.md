# Practice experience update — September 27, 2026

This pass improves the existing local-first guitar school without changing its 365-day curriculum or overwriting saved lesson progress.

## Implemented

- Home now creates a 10-, 20-, or 30-minute routine: overdue recall or tuning, the current lesson, and an application activity from the library. Recommendations respect lesson difficulty, musical focus, related lesson material, and eligible favorites.
- First-run setup and the practice plan expose time, weekly frequency, and musical focus preferences.
- An app-wide timer follows navigation, supports pause/resume, checkpoints active time, pauses when hidden, and restores paused after a reload. Saving requires at least one minute; notes and time are saved locally. Starting a second timer cannot replace an unfinished one.
- The profile includes a seven-day journal and goal-day totals. Only saved timed sessions count toward minutes; existing lesson self-checks remain separate. Mistaken journal entries can be deleted.
- Tab playback supports numbered phrase boundaries, repeat, audible count-in, 25–150% speed, effective BPM, and cursor following. Final sustained notes can finish. Playback stops on hiding the page, score changes, navigation, and another audio owner's takeover. Audio startup failures are visible and recoverable.
- Library favorites are named native buttons alongside selection buttons, with pressed states and no nested interactive elements.

## Research informing the changes

Primary sources checked September 27, 2026:

- [JustinGuitar: how the course works](https://www.justinguitar.com/faq/how-justinguitar-works) and [practice routines](https://www.justinguitar.com/modules/practice-better-finger-gym-exercise): stepwise learning and practical routines informed the short daily plan.
- [Fender Play overview](https://play-support.fender.com/hc/en-us/articles/44538464500507-What-is-Fender-Play): goal-based paths and practice activities informed configurable practice preferences.
- [Yousician guitar](https://yousician.com/guitar): structured skills and immediate playing feedback highlight the need for clear progression and truthful feedback. GuitarRemedy's reflections are self-assessments, not microphone grading.
- [TrueFire tools and paths](https://truefire.com/how-it-works): slow playback and looping informed phrase practice controls.
- [Guitar Tricks course navigation](https://support.guitartricks.com/hc/en-us/articles/40258932500119-How-do-I-navigate-the-Fundamentals-Core-Learning-System): sequential fundamentals and repeatable lesson sections support the same practice priorities.

## Remaining competitive gaps

This update does not establish superior learning outcomes or complete feature parity. Professionally filmed multi-angle instruction, a licensed contemporary song catalog, validated note/rhythm assessment, teacher feedback, and cross-device progress sync remain substantial separate work. Existing free content and private local data remain the product's foundation.

## Validation and release scope

All 307 tests in 37 frontend test files pass, including 14 new timer, recommendation, phrase-boundary, and playback lifecycle tests. TypeScript checking and the production web build pass. Browser checks cover the daily-plan link into a song, timer persistence across navigation/reload, and responsive presentation. Browser automation pointer actions were inconsistent; keyboard activation was used where needed. Acoustic accuracy and Android/Windows packaged builds were not tested in this pass.

Changes are local source edits and a web production build. No installer, release, or deployment is published by this update. Vite's existing desktop-import and large asynchronous audio-model chunk warnings remain.
