// Runs the shipped audio→MIDI code (src/lib/audioToMidi.ts and the helpers of
// basicPitchAssist.ts) on deterministic signals and note sets, and writes what it returns to
// core/tests/fixtures/audio_to_midi.json.gz for core/tests/audio_to_midi.rs.
// The Basic Pitch model runs in gen-basic-pitch.ts. Run from the repo root:
//   npx vite-node remedyui/tools/gen-audio-to-midi.ts
import { join } from 'node:path'
import { Lcg, type Recipe, type ToneSpec, midiHz, render, src, stats, write } from './gen-shared'

const A = await import(join(src, 'lib', 'audioToMidi.ts'))
const B = await import(join(src, 'lib', 'basicPitchAssist.ts'))

type Note = {
  pitch: number
  start: number
  duration: number
  velocity: number
  timeSec: number
  durationSec: number
  confidence?: number
  articulation?: string
  bendTarget?: number
}

// --- Random note sets ---
function noteSet(seed: number, count: number): Note[] {
  const rng = new Lcg(seed)
  const out: Note[] = []
  let t = rng.next() * 0.2
  for (let k = 0; k < count; k++) {
    const r = rng.next()
    if (r >= 0.3) t += 0.04 + rng.next() * 0.45
    else t += rng.next() * 0.03
    const pitch = 36 + Math.floor(rng.next() * 52)
    const durationSec = 0.03 + rng.next() * 0.6
    const c = rng.next()
    const velocity = 30 + Math.floor(rng.next() * 97)
    const note: Note = {
      pitch,
      start: Math.round((t / 0.6) * 480),
      duration: Math.max(1, Math.round((durationSec / 0.6) * 480)),
      velocity,
      timeSec: t,
      durationSec,
    }
    if (c > 0.08) note.confidence = c
    if (rng.next() < 0.1) note.articulation = 'slide'
    out.push(note)
  }
  return out
}
const sets = [0, 1, 2, 3, 5, 8, 9, 11, 12, 17, 24, 40, 80].map((count, i) => noteSet(1000 + i * 31, count))
// A clean ascending line and a chord pad, like the unit tests.
sets.push(
  Array.from({ length: 12 }, (_, i) => ({
    pitch: 60 + [0, 2, 4, 5, 7, 9, 11, 12][i % 8],
    start: i * 240,
    duration: 220,
    velocity: 88,
    timeSec: i * 0.3,
    durationSec: 0.27,
    confidence: 0.8 - (i % 3) * 0.05,
  })),
  [
    { pitch: 55, start: 0, duration: 400, velocity: 80, timeSec: 0, durationSec: 0.4, confidence: 0.75 },
    { pitch: 59, start: 0, duration: 400, velocity: 82, timeSec: 0.01, durationSec: 0.4, confidence: 0.78 },
    { pitch: 62, start: 0, duration: 400, velocity: 85, timeSec: 0.015, durationSec: 0.4, confidence: 0.8 },
    { pitch: 67, start: 480, duration: 400, velocity: 84, timeSec: 0.5, durationSec: 0.4, confidence: 0.8 },
  ],
)

const each = <O>(variants: O[], f: (n: Note[], o: O) => unknown) =>
  sets.map((n) => variants.map((o) => f(n, o)))

const noteFns = {
  sets,
  quantize: each(
    [
      {},
      { tempoBpm: 120, gridDivisions: 8, strength: 1, swing: 'medium' },
      { tempoBpm: 90, ticksPerQuarter: 960, gridDivisions: 16, strength: 0.5, swing: 'light' },
    ],
    (n, o) => A.quantizeDetectedNotes(n, o),
  ),
  merge: each([{}, { samePitchOnly: false }, { ticksPerQuarter: 960 }], (n, o) => A.mergeAdjacentNotes(n, o)),
  ghost: each([{}, { minDurationSec: 0.2, minVelocity: 60 }], (n, o) => A.dropGhostNotes(n, o)),
  tempo: each([{}, { defaultBpm: 90, minBpm: 70, maxBpm: 140 }], (n, o) => A.estimateTempoFromNotes(n, o)),
  articulations: each([100, 60], (n, t) => A.detectArticulations(n, { tempoBpm: t })),
  retempo: each([120, 75, 0], (n, t) => A.retempoDetectedNotes(n, t)),
  refine: each(
    [
      { monophonic: true },
      { monophonic: false },
      {},
      { voiceMode: 'multi', maxVoices: 3, swing: 'light', tempoBpm: 120 },
      { quantize: false, detectArticulations: false, tempoBpm: 80 },
      { voiceMode: 'mono', maxVoices: 1, gridDivisions: 8 },
    ],
    (n, o) => A.refineDetectedNotes(n, o),
  ),
  voices: each(
    [{}, { maxVoices: 2, clusterSec: 0.08, minConf: 0.4 }, { maxVoices: 9 }],
    (n, o) => B.extractPlayableVoices(n, o),
  ),
  thin: each([4, 2], (n, m) => B.thinToGuitarLead(n, m)),
  mono: each([{}, { maxJump: 4, minGapSec: 0.08 }], (n, o) => B.extractMonophonicMelody(n, o)),
  score: sets.map((n) => B.scoreDetectedMelody(n)),
  multi: sets.map((n) => [B.hasMultipitchContent(n), B.hasMultipitchContent(n, 0.01)]),
  prefer: sets.map((n) => B.preferBasicPitchNotes(n)),
  race: sets.map((n, i) => {
    const other = sets[(i + 5) % sets.length]
    return A.racePitchEngines([
      { engine: 'autocorr', notes: n },
      { engine: 'basic-pitch', notes: other },
    ])
  }),
}

const bpRng = new Lcg(77)
const bpNotes = Array.from({ length: 40 }, () => ({
  startTimeSeconds: bpRng.next() * 8 - 0.1,
  durationSeconds: bpRng.next() * 0.8,
  pitchMidi: 30 + bpRng.next() * 65,
  amplitude: bpRng.next() * 1.1,
}))
const bp = {
  notes: bpNotes,
  cases: [
    [100, 480, 440],
    [120, 480, 432],
    [0, 960, 466],
    [400, 480, NaN],
  ].map(([tempo, tpq, a4]) => ({ tempo, tpq, a4, r: B.basicPitchNotesToDetected(bpNotes, tempo, tpq, a4) })),
  resample: [
    [44100, 22050],
    [22050, 22050],
    [16000, 22050],
    [0, 22050],
  ],
}

const grids = [
  [4, 120, [4, 4], 'none'],
  [10.3, 87, [3, 4], 'light'],
  [2, 0, undefined, 'none'],
  [1, 1000, [7, 8], 'medium'],
  [-1, 100, [4, 4], 'none'],
].map(([d, t, sig, swing]) => ({
  d,
  t,
  sig,
  swing,
  r: A.buildBeatGrid(d as number, t as number, { timeSig: sig as [number, number] | undefined, swing: swing as 'none' }),
}))

const blends = [
  [118, 120],
  [100, 140],
  [60, 120],
  [150, 75],
  [200, 100],
  [55, 90],
  [90, 40],
  [130, 65],
  [NaN, 100],
  [180, 90],
].map(([e, n]) => ({ e, n, r: A.blendTempoEstimates(e, n), r6: A.blendTempoEstimates(e, n, { maxDelta: 6 }) }))

// --- Random pitch frame streams ---
function frameSet(seed: number, count: number) {
  const rng = new Lcg(seed)
  let midi = 50 + Math.floor(rng.next() * 20)
  return Array.from({ length: count }, (_, i) => {
    const r = rng.next()
    if (r < 0.15) midi += 12 * (rng.next() < 0.5 ? 1 : -1)
    else if (r < 0.45) midi += Math.floor(rng.next() * 5) - 2
    midi = Math.max(36, Math.min(88, midi))
    return { timeSec: i * 0.038 + (rng.next() < 0.1 ? 0.2 : 0), hz: midiHz(midi), midi, confidence: rng.next() }
  })
}
const frameSets = [0, 1, 2, 3, 6, 20, 60, 150].map((c, i) => frameSet(500 + i, c))
const frameFns = {
  sets: frameSets,
  repair: frameSets.map((f) => A.repairOctaveFrames(f)),
  filter: frameSets.map((f) => [A.filterLowConfidenceFrames(f), A.filterLowConfidenceFrames(f, { minConfidence: 0.5, minRun: 3 })]),
  median: frameSets.map((f) => A.medianFilterMidiFrames(f)),
  notes: frameSets.map((f) => [
    A.framesToNotes(f),
    A.framesToNotes(f, { tempoBpm: 120, quantize: false, minDurationSec: 0.05, maxGapSec: 0.2 }),
  ]),
  score: frameSets.map((f) => A.scorePitchFrames(f)),
}

// --- Signals ---
const pluck = [1, 0.5, 0.3, 0.15]
const tone = (m: number, start: number, dur: number, amp = 0.3, harm = pluck): ToneSpec => ({ hz: midiHz(m), start, dur, amp, harm })
const melody: ToneSpec[] = [60, 64, 67, 72, 71, 67, 64, 62].map((m, i) => tone(m, 0.05 + i * 0.36, 0.34))
const recipes: Record<string, Recipe> = {
  melody: { sr: 22050, seconds: 3.1, notes: melody, noise: { amp: 0.002, seed: 9 } },
  band: {
    sr: 44100,
    seconds: 6,
    notes: [
      ...[69, 71, 72, 74, 76, 74, 72, 71, 69, 67, 69, 72, 76, 79, 76, 72].map((m, i) => tone(m, 0.1 + i * 0.36, 0.33, 0.28)),
      ...[45, 45, 41, 43].map((m, i) => tone(m, i * 1.5, 1.45, 0.35, [1, 0.4])),
    ],
    clicks: { every: 22050, len: 300, amp: 0.6 },
    noise: { amp: 0.01, seed: 21 },
  },
  chords: {
    sr: 22050,
    seconds: 4,
    notes: [
      [55, 59, 62],
      [57, 60, 64],
      [53, 57, 60],
      [55, 59, 62, 67],
    ].flatMap((ch, i) => ch.map((m) => tone(m, i * 0.95 + 0.02, 0.9, 0.2))),
  },
  clicks16k: { sr: 16000, seconds: 2, notes: [tone(69, -0.2, 3, 0.4, [1])], clicks: { every: 3200, len: 30, amp: 0.7 } },
  silence: { sr: 22050, seconds: 1, notes: [] },
  tiny: { sr: 22050, seconds: 0, n: 100, notes: [tone(69, 0, 1)] },
}
const pcm: Record<string, Float32Array> = Object.fromEntries(Object.entries(recipes).map(([k, r]) => [k, render(r)]))

const signalCase = (name: string) => {
  const s = pcm[name]
  const sr = recipes[name].sr
  const win = Math.floor(sr * 0.09)
  const windows = [0.1, 0.5, 1.2].map((at) => {
    const i = Math.floor(at * sr)
    const fr = s.subarray(i, i + win)
    return { at, hz: A.detectPitchHz(fr, sr), yin: A.detectPitchYinConvert(fr, sr), yinOpts: A.detectPitchYinConvert(fr, sr, { minHz: 100, maxHz: 900, threshold: 0.2, rmsGate: 0.02 }) }
  })
  const sep = A.separateHpss(s, sr)
  const sep2 = A.separateHpss(s, sr, { hop: 300, winFrames: 8, leadMix: 0.6 })
  const raw = A.detectTempoBpm(s, sr)
  const best = A.pickBestMelodyStem(s, sr, { a4: 440 })
  const trimmed = A.trimSamples(s, sr, 1.5)
  return {
    name,
    windows,
    frames: A.trackPitchFrames(s, sr),
    framesOpts: A.trackPitchFrames(s, sr, { hopSec: 0.03, windowSec: 0.06, minConfidence: 0.4, a4: 432 }),
    gate: stats(A.gateDrumTransients(s, sr, { strength: 0.5 })),
    gate2: stats(A.gateDrumTransients(s, sr, { strength: 2, longMs: 10 })),
    harm: stats(A.harmonicEmphasis(s, sr)),
    harm2: stats(A.harmonicEmphasis(s, sr, { smoothMs: 10, mix: 0.3 })),
    band: stats(A.emphasizeMelodyBand(s, sr)),
    band2: stats(A.emphasizeMelodyBand(s, sr, { leadMode: false, hpHz: 100, strength: 0.5 })),
    hpss: { h: stats(sep.harmonic), p: stats(sep.percussive), l: stats(sep.lead) },
    hpss2: { h: stats(sep2.harmonic), p: stats(sep2.percussive), l: stats(sep2.lead) },
    tempo: raw,
    tempoOpts: A.detectTempoBpm(s, sr, { defaultBpm: 90, minBpm: 70, maxBpm: 150 }),
    snap: [raw, 118, 40, 250, NaN, 61].map((b) => A.snapTempoBpm(b, s, sr)),
    snapOpts: A.snapTempoBpm(raw, s, sr, { minBpm: 50, maxBpm: 200 }),
    best: { stem: best.stem, score: best.score, pcm: stats(best.pcm) },
    trimmed: { len: trimmed.samples.length, sec: trimmed.trimSec },
    resample: bp.resample.map(([f, t]) => stats(B.resampleMono(s, f, t))),
    onsets: [sets[9], sets[13]].map((n) =>
      [{}, { strength: 1, searchSec: 0.08, tempoBpm: 100 }].map((o) => A.snapNotesToOnsets(n, s, sr, o)),
    ),
  }
}
const signals = Object.keys(recipes).map(signalCase)

// --- Pipelines ---
const english = (w: string[]) => w
const runPcm = (name: string, opts: Record<string, unknown>, sideName?: string) => {
  const progress: Array<[number, string]> = []
  const r = A.pcmToMidi(pcm[name], recipes[name].sr, {
    ...opts,
    sidePcm: sideName ? pcm[sideName] : undefined,
    onProgress: (p: number, m: string) => progress.push([p, m]),
  })
  return {
    name,
    opts,
    side: sideName ?? null,
    notes: r.notes,
    tempoBpm: r.tempoBpm,
    detectedTempoBpm: r.detectedTempoBpm,
    durationSec: r.durationSec,
    sampleRate: r.sampleRate,
    analyzedSec: r.analyzedSec,
    trimSec: r.trimSec,
    warnings: english(r.warnings),
    midiNotes: r.midi.notes.length,
    progress,
  }
}
// A detuned copy for a side channel with its own content.
recipes.bandSide = { ...recipes.band, notes: [52, 55, 59, 64, 59, 55].map((m, i) => tone(m, 0.2 + i * 0.9, 0.8, 0.3)), clicks: undefined }
pcm.bandSide = render(recipes.bandSide)
const pipelines = [
  runPcm('melody', {}),
  runPcm('melody', { skipHpss: true, skipMelodyBand: true, stem: 'mix', tempoBpm: 100 }),
  runPcm('band', {}),
  runPcm('band', { maxSec: 4, a4: 432, tempoBpm: 96 }),
  runPcm('band', { stem: 'harmonic', noteCap: 5 }),
  runPcm('band', {}, 'bandSide'),
  runPcm('chords', { stem: 'lead' }),
  runPcm('clicks16k', { tempoBpm: 120, maxSec: 1.5, stem: 'lead' }),
  runPcm('clicks16k', { stem: 'auto', maxSec: 1.5 }),
  runPcm('silence', {}),
  runPcm('tiny', {}),
]

// --- Decoded-file paths: a fake Web Audio decoder hands over our channels. ---
let decoded: { channels: Float32Array[]; sampleRate: number } = { channels: [], sampleRate: 22050 }
class FakeAudioContext {
  async decodeAudioData() {
    const { channels, sampleRate } = decoded
    return { numberOfChannels: channels.length, length: channels[0].length, sampleRate, getChannelData: (c: number) => channels[c] }
  }
  async close() {}
}
Object.assign(globalThis, { AudioContext: FakeAudioContext })
const drafts = []
for (const [chs, opts] of [
  [['melody'], {}],
  [['band', 'bandSide'], { maxSec: 3 }],
  [['chords'], { voiceMode: 'multi', swing: 'light', drumGate: false, tempoBpm: 100 }],
  [['band', 'band'], { stems: ['mix', 'side', 'percussive'], skipMelodyBand: true, a4: 445 }],
] as Array<[string[], Record<string, unknown>]>) {
  decoded = { channels: chs.map((c) => pcm[c]), sampleRate: recipes[chs[0]].sr }
  const r = await A.convertStemDrafts(new ArrayBuffer(8), opts)
  drafts.push({ channels: chs, opts, r: r.map((d: { stem: string; notes: unknown; score: number }) => ({ stem: d.stem, notes: d.notes, score: d.score })) })
}

const misc = {
  mono: [
    [[[1, 1, 1], [0, 0, 0]], 'mid'],
    [[[1, 1, 1], [0, 0, 0]], 'average'],
    [[[1, 1, 1], [0, 0, 0]], 'side'],
    [[[0.25, -0.5], [0.5, 1], [1, 1]], 'average'],
    [[[0.3, 0.2]], 'mid'],
  ].map(([chs, mode]) => {
    const c = (chs as number[][]).map((x) => new Float32Array(x))
    return { chs, mode, r: Array.from(A.audioBufferToMono({ numberOfChannels: c.length, length: c[0].length, getChannelData: (k: number) => c[k] }, { mode: mode as 'mid' })) }
  }),
  midSide: [
    ['band', 'bandSide'],
    ['band', 'band'],
    ['melody'],
  ].map((chs) => {
    const c = chs.map((x) => pcm[x])
    const r = A.audioBufferToMidSide({ numberOfChannels: c.length, length: c[0].length, getChannelData: (k: number) => c[k] })
    return { chs, mid: stats(r.mid), side: r.side ? stats(r.side) : null }
  }),
  synth: [
    [[{ hz: 440, startSec: 0, durationSec: 0.35 }, { hz: 494, startSec: 0.4, durationSec: 0.35 }], 22050, 1.0],
    [[{ hz: 220, startSec: 0.1, durationSec: 0.2 }], 16000, undefined],
    [[], 8000, undefined],
  ].map(([tones, sr, total]) => ({ tones, sr, total, r: stats(A.synthesizeTonePcm(tones as never, sr as number, total as number | undefined)) })),
  hzToMidi: [
    [440, 440],
    [432, 432],
    [440, 432],
    [0, 440],
    [-3, 440],
    [27.5, 440],
    [4186, 445],
  ].map(([hz, a4]) => ({ hz, a4, r: A.hzToMidi(hz, a4) })),
  midiToHz: [
    [69, 440],
    [60, 432],
    [21, 440],
    [108.5, 441],
  ].map(([m, a4]) => ({ m, a4, r: A.midiToHz(m, a4) })),
  register: [-1, 30, 40, 46.5, 47, 52, 76, 80, 84, 86, 88, 89, NaN].map((m) => ({ m, r: A.guitarRegisterScore(m) })),
  detected: A.detectedToMidiNotes(sets[8]),
}

write('audio_to_midi.json.gz', { notes: noteFns, bp, grids, blends, frames: frameFns, recipes, signals, pipelines, drafts, misc })
