// Runs the shipped play-along scheduling (src/lib/audio.ts) with `tone` swapped for a recorder
// (fake-tone.ts) and writes what it scheduled, plus the theory lookups it used, to
// core/tests/fixtures/synth_plan.json.gz for core/tests/synth_plan.rs. Run from the repo root:
//   npx vite-node --config remedyui/tools/vite.synth-plan.config.ts remedyui/tools/gen-synth-plan.ts
import { join } from 'node:path'
import { log } from './fake-tone'
import { src, write } from './gen-shared'

const S = await import(join(src, 'lib', 'audio.ts'))
const TH = await import(join(src, 'lib', 'theory.ts'))

type Ev = { midis: number[]; index: number; time: number }
const record = async (call: (onNotes: (e: Ev) => void) => Promise<unknown>) => {
  log.notes.length = 0
  const highlights: Ev[] = []
  const ret = await call((e) => highlights.push(e))
  return { ret: ret ?? null, notes: log.notes.map(([hz, dur, time]) => ({ hz, dur, time: time ?? null })), highlights }
}

const scaleRoot = (root: string) => TH.nameToMidi(/\d/.test(root) ? root : `${root}3`)
const scales = []
for (const [root, id, opts] of [
  ['C', 'major', {}],
  ['A', 'minor_pentatonic', { octaves: 2, reverse: true, bpm: 100, a4: 432 }],
  ['Eb', 'blues', { bpm: 60 }],
  ['F#', 'dorian', { octaves: 0 }],
] as Array<[string, string, Record<string, unknown>]>) {
  scales.push({
    root,
    id,
    opts,
    rootMidi: scaleRoot(root),
    pcs: TH.scalePitchClasses(root, id),
    ...(await record((onNotes) => S.playScale(root, id, { ...opts, onNotes }))),
  })
}

const chords = []
for (const [root, q, opts] of [
  ['G', 'maj', {}],
  ['E2', 'm7', { arpeggio: true, bpm: 120 }],
  ['C', 'dom7', { a4: 466 }],
] as Array<[string, string, Record<string, unknown>]>) {
  chords.push({
    root,
    q,
    opts,
    midis: TH.chordNotes(root.replace(/\d/g, '') || root, q),
    ...(await record((onNotes) => S.playChord(root, q, { ...opts, onNotes }))),
  })
}

const progressions = []
for (const [symbols, opts] of [
  [['G', 'Em', 'C', 'D'], {}],
  [['A', 'Xyz', 'F#m7b5', 'Bb'], { bpm: 90, beatsPerChord: 4, a4: 445 }],
  [[], { bpm: 120 }],
] as Array<[string[], Record<string, unknown>]>) {
  const resolved = symbols.map((sym) => {
    const p = TH.parseChordSymbol(sym)
    const chord = p ? TH.CHORDS[p.chordId] : null
    return p && chord ? { rootMidi: TH.nameToMidi(`${p.root}3`), rootPc: TH.noteToPc(p.root), intervals: chord.intervals } : null
  })
  progressions.push({ symbols, opts, resolved, ...(await record((onNotes) => S.playProgression(symbols, { ...opts, onNotes }))) })
}

const sequences = []
for (const [midis, opts] of [
  [[60, 62, 64], { holdSec: 0.02, bpm: 140, gapBeats: 1 }],
  [[], {}],
  [[40, 52, 64, 76], { noteBeats: 1, a4: 450 }],
] as Array<[number[], Record<string, unknown>]>) {
  sequences.push({ midis, opts, ...(await record((onNotes) => S.playMidiSequence(midis, { ...opts, onNotes }))) })
}

const singles = [
  { what: 'playNote 64 0.01', ...(await record(() => S.playNote(64, 0.01))) },
  { what: 'playNote 64 default', ...(await record(() => S.playNote(64))) },
  { what: 'playFret 5 3 dropD', ...(await record(() => S.playFret(5, 3, [38, 45, 50, 55, 59, 64]))) },
  { what: 'playFret 0 5', ...(await record(() => S.playFret(0, 5))) },
  { what: 'playMidiNote 69 a4 432', ...(await record(() => S.playMidiNote(69, '8n', 1.5, { a4: 432 }))) },
]

const a4 = [440, 432, 300, 480, 480.5, NaN, 400].map((hz) => {
  S.setPlaybackA4(hz)
  return { hz, r: S.getPlaybackA4(), hz69: S.midiNoteHz(69), hz60at0: S.midiNoteHz(60, 0) }
})
S.setPlaybackA4(440)
const pcs = [[], [60, 64, 67, 72], [-1, 13], [-1], [13, 25], [-13, 0, 127]].map((m) => ({ m, r: S.midisToPitchClasses(m) }))

write('synth_plan.json.gz', { synth: log.synth, scales, chords, progressions, sequences, singles, a4, pcs })
