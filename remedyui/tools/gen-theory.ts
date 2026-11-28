// Parity fixtures for core/src/theory.rs: `npx vite-node remedyui/tools/gen-theory.ts`.
import { load, rng, write } from './gen-common'

const T = await load('lib/theory.ts')
const R = rng(1)
const attempt = (f: () => unknown) => {
  try {
    return f()
  } catch {
    return null
  }
}

const noteInputs = [
  'C', 'c', 'C#', 'Db', 'db', 'Cb', 'Fb', 'E#', 'B#', 'A♯', 'B♭', ' g ', 'H', '', 'CB', 'bb', 'X#', 'Abb',
]
const names = ['A4', 'C-1', 'Cb4', 'B#3', 'e2', 'F#', 'Bb10', 'A', 'A4x', 'H2', '', 'G♯5', 'D♭-2', 'A--1', 'A-']
const qualities = [
  '', 'maj', 'Major', '△', 'Δ', 'm', 'MIN', '-', '7', 'dom7', 'maj7', '△7', 'Δ7', 'm7', '-7', 'dim', '°', 'o',
  'dim7', '°7', 'o7', 'm7b5', 'ø', 'ø7', 'halfdim', 'aug', '+', 'sus', 'sus2', 'sus4', '9', 'add9', '6', 'm6',
  'min6', '5', 'power', 'maj7#11', 'm7b9', 'min7b5add', 'dim7x', 'dimx', '+5', 'sus2x', 'susx', 'add9x', '9sus',
  'm69', '69', '7#9', 'mb6', '-x', 'zzz', '13', 'M7',
]
const symbols = [
  'C', 'Am', 'G7', 'Fmaj7', 'Bm7b5', 'Dsus4', 'bb', 'F#m', 'H', '', 'E♭maj7', 'c  add9', 'A\nb', ' G ', 'Cbm', 'E#7',
]
const tunings = Object.values(T.TUNINGS).map((t: any) => t.midi)

const runs = []
for (let n = 0; n < 220; n++) {
  const tuning = R.pick(tunings) as number[]
  const length = R.int(0, 24)
  const wide = n % 5 === 0
  let pitch = R.int(40, 76)
  const midis: number[] = []
  const onsets: number[] = []
  let t = 0
  for (let i = 0; i < length; i++) {
    pitch = wide ? R.int(30, 95) : Math.max(36, Math.min(88, pitch + R.int(-7, 7)))
    midis.push(pitch)
    onsets.push(t)
    if (R.next() > 0.35) t += R.pick([0.25, 0.5, 1])
  }
  const preferPosition = R.pick(['auto', 'open', 'mid'])
  const plain = T.frettingSequence(midis, tuning, { preferPosition })
  const chordal = T.frettingSequence(midis, tuning, { onsets, preferPosition })
  runs.push({
    tuning,
    midis,
    onsets,
    preferPosition,
    plain,
    chordal,
    smoothPlain: T.smoothFrettingRun(plain, tuning),
    smoothChordal: T.smoothFrettingRun(chordal, tuning),
    grip: T.fretChordVoices(midis.slice(0, 9), tuning),
  })
}

const singles = []
for (let n = 0; n < 300; n++) {
  const midi = R.int(30, 90)
  const tuning = R.pick(tunings) as number[]
  const preferFret = R.int(0, 15)
  const preferString = R.next() > 0.5 ? R.int(0, 5) : null
  const maxFret = R.pick([12, 17, 24])
  const positionCenter = R.int(0, 12)
  singles.push({
    midi,
    tuning,
    preferFret,
    preferString,
    maxFret,
    positionCenter,
    out: T.frettingForMidi(midi, tuning, preferFret, {
      preferString: preferString ?? undefined,
      maxFret,
      positionCenter,
    }),
  })
}

const keys = []
for (let n = 0; n < 80; n++) {
  const pcs = Array.from({ length: R.int(0, 12) }, () => R.int(-12, 90))
  const d = T.detectKeyAndScale(pcs)
  const window = R.int(0, 5)
  const prefer = R.int(0, 9)
  keys.push({ pcs, key: d, prefer, window, forPcs: T.frettingForPcs(pcs.slice(0, 5), undefined, prefer, window) })
}

const scaleIds = [...Object.keys(T.SCALES), 'nope', '', 'natural_Minor']

write('theory.json', {
  scales: T.SCALE_LIST,
  chords: Object.values(T.CHORDS),
  tunings: Object.entries(T.TUNINGS).map(([id, t]: any) => ({ id, ...t })),
  resolveScale: scaleIds.map((id) => [id, T.resolveScaleId(id)]),
  notes: noteInputs.map((n) => [n, attempt(() => T.noteToPc(n))]),
  names: names.map((n) => [n, attempt(() => T.nameToMidi(n)), attempt(() => T.noteToMidi(n, 2))]),
  qualities: qualities.map((q) => [q, T.resolveChordId(q), T.chordNotes('E', q)]),
  symbols: symbols.map((s) => [s, T.parseChordSymbol(s)]),
  spelled: Array.from({ length: 150 }, (_, i) => {
    const midi = R.int(-5, 100)
    const root = R.int(0, 11)
    const scale = R.pick(scaleIds)
    return [midi, root, scale, T.midiToNameInKey(midi, root, scale), T.midiToName(midi), i % 12]
  }),
  perScale: scaleIds.map((id, i) => ({
    id,
    root: i % 12,
    pcs: T.scalePitchClasses(i % 12, id),
    names: T.scaleNoteNames(T.pcToName(i % 12), id),
    degrees: Array.from({ length: 12 }, (_, pc) => T.degreeLabel(i % 12, pc, id)),
  })),
  chordPcs: Object.keys(T.CHORDS).map((id, i) => [i % 12, id, T.chordPitchClasses(i % 12, id)]),
  boards: [
    { tuning: tunings[0], frets: 15, root: 4, scale: 'minor_pentatonic', lefty: false },
    { tuning: tunings[1], frets: 5, root: 10, scale: 'majorPentatonic', lefty: true },
  ].map((o) => ({
    ...o,
    out: T.buildFretboard({ tuning: o.tuning, frets: o.frets, root: o.root, scaleId: o.scale, lefty: o.lefty }),
  })),
  positions: [
    [[0, 4, 7], tunings[0], 0, 12],
    [[-1, 15], tunings[2], 3, 9],
  ].map((a: any) => [...a, T.scalePositions(a[0], a[1], a[2], a[3])]),
  caged: [0, 5, 10].map((r) => [r, T.cagedShapes(T.pcToName(r), 'minor')]),
  intervals: Array.from({ length: 30 }, (_, i) => [i - 14, T.intervalName(i - 14), T.transposePc(5, i - 14)]),
  runs,
  singles,
  keys,
})
