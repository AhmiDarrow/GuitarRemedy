<p align="center">
  <img src="public/assets/brand-mark.png" alt="GuitarRemedy" width="96" height="96" />
</p>

<h1 align="center">GuitarRemedy</h1>

<p align="center">
  <strong>Learn guitar in the Dark Forest.</strong><br />
  Lessons that listen · interactive scales · full tabs · free library · song → tabs · Day 1–365 private lessons
</p>

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="#features">Features</a> ·
  <a href="docs/wiki/README.md">Wiki</a> ·
  <a href="#updates">Updates</a> ·
  <a href="#license">License</a>
</p>

<p align="center">
  <img src="public/assets/hero-dark-forest.png" alt="GuitarRemedy Dark Forest hero" width="720" />
</p>

---

**Hi I'm Ahmi, hope this helps!**

GuitarRemedy is a local-first guitar school you can actually practice in — not a wall of PDFs. Open a scale on the fretboard, play a public-domain song in tab, walk a guided lesson every day for a year and let the app listen to how it went, or drop an MP3 and get a candidate tab you can clean up and keep forever.

| | |
|---|---|
| **Platforms** | Windows · Android · Linux (native, on RemedyUI) |
| **Theme** | Dark Forest (mint · lime · void green) |
| **Data** | On-device progress, favorites, **Your tabs** |
| **Content** | Public-domain / traditional / original study only |

---

## Features

**Let me hear you play:** in a lesson or under a built-in tab, the app can listen through the microphone, one note at a time, and tell you which string rang clear, which was muted and which note was a fret off. A chord is checked string by string. It is optional, nothing is recorded, and nothing leaves the device. [What the teaching rests on](TEACHING-EVIDENCE.md).

**Practice workflow:** choose a 10-, 20-, or 30-minute daily plan, carry a timer between lessons and songs, and keep a local practice journal with weekly goals. In tabs, select a numbered phrase, slow it down, count in, and repeat it. See the [practice update notes](docs/PRACTICE-UPGRADE-2026-09-27.md).

| Surface | What you get |
|---------|----------------|
| **Practice** | Interactive fretboard · scales & modes · degrees · lefty · play-along · tuner · metronome |
| **Library** | Scales, chords, riffs, 23 public-domain songs written out note by note · search & filters · **Your tabs** |
| **Learn** | **365** private-lesson days — warm-up → teach → guided → jam → cool-down · **Let me hear you play** |
| **Upload** | Audio → MIDI → tabs · MIDI / MusicXML solid · GP best-effort · editor · export |
| **Wiki** | In-app guitar & music theory encyclopedia (also under `docs/wiki/`) |
| **About** | Ahmi blurb · GitHub · Releases · Patreon · Check for updates |

### Song → tabs (honest path)

1. **Solid:** `.mid` / MusicXML (Guitar Pro when GPIF parses) → tabs + scale map  
2. **Audio:** decode → **HPSS lead stem** → **Basic Pitch** (Apache-2.0 multipitch assist, free model in `public/models/basic-pitch`) or autocorrelation fallback → tempo → MIDI → fretting → auto-clean  
3. **Human loop:** Edit (pitch ±1, keep first N bars, Clean up) → save to **Your tabs** → `.grtab.json` / MIDI / ASCII  

```mermaid
flowchart LR
  audio[MP3 · WAV · FLAC · …] --> stem[HPSS lead stem] --> pitch[Basic Pitch<br/>or autocorrelation] --> midi[tempo → MIDI]
  file[MIDI · MusicXML · Guitar Pro] --> midi
  midi --> fret[fretting + auto-clean] --> edit[Edit by ear] --> keep[(Your tabs<br/>.grtab.json · MIDI · ASCII)]
```

**Accepted audio:** MP3, WAV, M4A, OGG/Opus, FLAC, AAC/MP4, WebM, AIFF, CAF, WMA (when the runtime can decode).  
**Accepted tabs:** MIDI, MusicXML/MXL, Guitar Pro (best-effort), `.grtab.json`.

Full-band mixes race **Auto stem** (lead / harmonic / mix via HPSS) before pitch — still **lead-biased drafts**, not multi-voice studio tabs. Clean single-note leads convert best. Always confirm by ear. Guitar Pro placeholders never auto-save; prefer MIDI/MusicXML when you have them.

Third-party licenses: [`docs/THIRD_PARTY.md`](docs/THIRD_PARTY.md) (MIT app · Apache-2.0 Basic Pitch · free content only).

---

## Quick start

Download the latest build for Windows, Android or Linux from
[Releases](https://github.com/AhmiDarrow/GuitarRemedy/releases/latest).

To build it yourself you need [Rust](https://rustup.rs/) and RemedyUI's `cargo-remedy`:

```bash
cd remedyui
cargo remedy run
cargo test --release --workspace
```

---

## Wiki

Deep theory and how-to live in two places:

| Place | Path |
|-------|------|
| **GitHub / offline markdown** | [`docs/wiki/`](docs/wiki/README.md) |
| **In the app** | **Wiki** in the nav (searchable) |

Topics include notes & intervals, scales & modes, chords & progressions, rhythm, the fretboard & CAGED, tunings, technique, tab reading, guitar facts, the 365 path, and the upload pipeline.

---

## Project layout

```
remedyui/        The app (Rust, RemedyUI)
  src/           shell, pages, widgets, audio, updates
  core/          theory, tuner, listening, tabs, song import, stores, lesson data
  pack/          release checks
src/i18n/        The eleven language catalogs the app ships
src/             The 0.3.x web app, kept as the source of those catalogs
public/assets/   Dark Forest art
docs/wiki/       Full markdown encyclopedia
.github/         ci.yml · release-sign.yml
```

---

## Updates

The app checks GitHub Releases for a newer version and offers it; it installs when you press Install, never over a running timer, sound, microphone, conversion or unsaved tab. Every download is signed and checked before it runs. How a release is made: [`remedyui/README.md`](remedyui/README.md).

---

## Stack

Rust · [RemedyUI](https://github.com/AhmiDarrow/RemedyUI) 3.0.1. The React web app in `src/` was the product up to 0.3.x and is kept for its catalogs and tests.

---

## License

MIT © Ahmi Darrow  

Built-in songs are **public-domain, traditional, or original study** material only. User uploads and **Your tabs** stay on your machine.  
Dependencies and the Basic Pitch model are **free/open licenses only** — see [`docs/THIRD_PARTY.md`](docs/THIRD_PARTY.md).

<p align="center">
  <sub>GitHub · Releases · <a href="https://www.patreon.com/AhmiDarrow">Patreon</a></sub>
</p>

"Hope this helps" - Ahmi
