# GuitarRemedy 2.0.0

The app can now listen to you play, and the built-in tunes are the real tunes.

## Let me hear you play

- **In a lesson or under a built-in tab**, press Start listening and play one note at a time. The app follows you and says what it heard: a note that rang clear, one that stopped too soon, a string that gave no note, or a different note and which way to move.
- **Chords are checked string by string**, the way a teacher checks them, so a muted or buzzing string shows up.
- **One thing to work on.** After a run it gives a count and one thing to change, not a list.
- **Hear it first** plays the notes for you. **Skip this note** moves on.
- It is optional. The microphone is on only while it listens, nothing is recorded, and nothing leaves your device. The self-check stays your own answer: the app listens, it does not grade.
- Rhythm is not judged, only the notes.
- Studies meant to ring together (arpeggios, rolls, Travis picking) are not listened to: the ear follows one note at a time.

## The music is right

- **The song tabs were not the tunes they named.** They are now: 23 melodies written out note by note, each in first position: Twinkle Twinkle, Ode to Joy, Yankee Doodle, Amazing Grace, Greensleeves, Aura Lee, Oh! Susanna, When the Saints, Silent Night, Jingle Bells, Joy to the World, Auld Lang Syne, Mary Had a Little Lamb, Row Row Row Your Boat, Frère Jacques, London Bridge, Happy Birthday, the Minuet in G, Für Elise, the Canon in D, Brahms' Lullaby, Red River Valley and Drunken Sailor.
- **33 tunes were removed** because no checked melody was ready for them. They will come back one at a time as they are transcribed. Seven studies whose notes did not match their titles, or that a tab cannot show properly (natural harmonics, drop D), were removed as well.
- **The tuner no longer reads some notes an octave low.** A clean G, D, high E or A could show as the string an octave below.
- Study riffs now match their titles (the A minor arpeggio was an E major shape, the C bass walk started on G, and others). The blues shuffle is a real twelve-bar shuffle, and the 12-bar progression plays all twelve bars.
- Lesson pictures: an octave is called an octave, scales and chords are spelled from their root with flats where the degree is flat, a lesson in G no longer shows a C scale, chord pictures no longer appear for words that are not chords, and the E5 power chord picture matches the lesson.
- Chord names such as M7, maj9 and 13 are read as major and dominant chords, not minor.

## Fixes

- A streak shows 0 once a day has been missed, instead of the old number.
- Saving a self-check lower than "Ready to move on" takes an earlier completion back.
- "Check for updates" with no connection says so, and an update already offered stays offered.
- A damaged save file is kept aside instead of being written over, and a failed save is tried again.
- Importing a tab file in the Library never replaces a tab you already have.
- Deleting one of Your tabs asks for a second press.
- A new page opens at its top. Changing a metronome setting while it clicks does not count in again.

## Under the hood

- GuitarRemedy now builds with RemedyUI 3.0.1. From this version on, the app refuses an update that is older than itself or was not signed for its own version.

Existing 1.0 installations update in place and keep their progress, journal, tabs and settings.

Why the app teaches the way it does, and where the evidence stops: TEACHING-EVIDENCE.md.
