// Runs the shipped tuner (src/lib/tuner.ts) on deterministic signals and writes what it
// returns to core/tests/fixtures/tuner.json.gz for the Rust parity test (core/tests/tuner.rs).
// Run from the repo root: npx vite-node remedyui/tools/gen-tuner.ts
import { join } from 'node:path'
import { type Recipe, midiHz, render, src, stats, write } from './gen-shared'

const T = await import(join(src, 'lib', 'tuner.ts'))

const steady = (hz: number, sr: number, n: number, amp: number, harm = [1], noise = 0, seed = 7): Recipe => ({
  sr,
  seconds: n / sr,
  n,
  notes: hz > 0 ? [{ hz, start: -0.5, dur: 1e6, amp, harm }] : [],
  noise: noise > 0 ? { amp: noise, seed } : undefined,
})

const guitar = [1, 0.55, 0.35, 0.2, 0.12]
const frames: Array<{ name: string; recipe: Recipe }> = [
  { name: 'A4 sine 44.1k', recipe: steady(440, 44100, 8820, 0.4) },
  { name: 'E2 sine 44.1k', recipe: steady(midiHz(40), 44100, 8820, 0.45) },
  { name: 'E4 sine 44.1k short', recipe: steady(midiHz(64), 44100, 5292, 0.4) },
  { name: 'A2 guitar 48k', recipe: steady(110, 48000, 8192, 0.3, guitar) },
  { name: 'G3 guitar 48k 4096', recipe: steady(196, 48000, 4096, 0.3, guitar) },
  { name: 'D3 noisy', recipe: steady(midiHz(50), 48000, 8192, 0.25, guitar, 0.03, 3) },
  { name: 'E2 +12c', recipe: steady(midiHz(40) * 2 ** (12 / 1200), 48000, 8192, 0.35, guitar) },
  { name: 'B3 -7c', recipe: steady(midiHz(59) * 2 ** (-7 / 1200), 44100, 8192, 0.3, guitar) },
  { name: 'strong 2nd harmonic', recipe: steady(98, 48000, 8192, 0.3, [0.25, 1, 0.3, 0.2]) },
  { name: 'near silence', recipe: steady(440, 44100, 4410, 0.0005) },
  { name: 'silence', recipe: steady(0, 48000, 2048, 0) },
  { name: 'white noise', recipe: steady(0, 48000, 8192, 0, [1], 0.3, 11) },
  { name: 'quiet noise', recipe: steady(0, 48000, 8192, 0, [1], 0.004, 5) },
  { name: '1000 Hz', recipe: steady(1000, 44100, 4096, 0.3) },
  { name: '60 Hz hum', recipe: steady(60, 48000, 8192, 0.3) },
  { name: '1300 Hz', recipe: steady(1300, 44100, 4096, 0.3) },
  { name: '16k native', recipe: steady(midiHz(55), 16000, 4096, 0.3, guitar) },
  { name: '22.05k 2048', recipe: steady(midiHz(64), 22050, 2048, 0.3, guitar) },
  { name: 'tiny', recipe: steady(440, 44100, 40, 0.3) },
  { name: 'drop D low', recipe: steady(midiHz(38), 48000, 8192, 0.35, guitar) },
]

const dropD = [38, 45, 50, 55, 59, 64]
const analyzeVariants = [
  { a4: 440, cents: 5, opts: {} },
  { a4: 440, cents: 5, opts: { guitarTemperament: true } },
  { a4: 432, cents: 3, opts: { rmsGate: 0.02 } },
  { a4: 440, cents: 5, opts: { focusString: 0, tuning: dropD } },
  { a4: 440, cents: 5, opts: { focusString: 1 } },
  { a4: 440, cents: 5, opts: { focusString: 7 } },
]

const frameCases = frames.map(({ name, recipe }) => {
  const f = render(recipe)
  const sr = recipe.sr
  const ds = T.downsampleFrame(f, sr)
  return {
    name,
    recipe,
    rms: T.frameRms(f),
    flux: T.spectralFlux(f),
    gate: T.shouldAnalyzeFrame(f, T.DEFAULT_RMS_GATE),
    yin: T.detectPitchYin(f, sr),
    yinBand: T.detectPitchYin(f, sr, { minHz: 90, maxHz: 400, threshold: 0.11, rmsGate: 0.01 }),
    mpm: T.detectPitchMpm(f, sr),
    mpmBand: T.detectPitchMpm(f, sr, { minHz: 90, maxHz: 400, rmsGate: 0.01 }),
    downsample: { sampleRate: ds.sampleRate, stats: stats(ds.frame) },
    phase: T.phaseVsTarget(f, sr, 440),
    phaseLow: T.phaseVsTarget(f, sr, 82.41),
    noiseGate: T.estimateNoiseFloorGate(f),
    analyze: analyzeVariants.map((v) => T.analyzeTunerFrame(f, sr, v.a4, v.cents, v.opts)),
  }
})

const tunings = [null, dropD, [38, 45, 50, 55, 59], [NaN, 200, -3, 50.6, 55.4, 64], [36, 43, 48, 53, 57, 62]]
const fns = {
  analyzeVariants,
  noteName: [-13, -1, 0, 11, 12, 40, 64, 69, 127, 128].map((m) => ({ m, r: T.noteNameFromMidi(m) })),
  cents: [
    [440, 440],
    [452.893, 440],
    [432, 432],
    [100, 432],
    [0, 440],
    [-5, 440],
    [82.41, 440],
    [1234.5, 441],
  ].map(([hz, a4]) => ({ hz, a4, r: T.centsOffPitch(hz, a4) })),
  opens: tunings.map((t) => ({ t, midis: T.openStringMidis(t), labels: T.openStringLabels(t) })),
  nearest: [40, 45, 64, 72, 38, 41.5, 52].flatMap((m) =>
    [null, dropD].map((t) => ({ m, t, max: 2, r: T.nearestGuitarString(m, 2, t) })),
  ),
  bands: [0, 1, 2, 3, 4, 5, 6].flatMap((s) =>
    [
      [440, 4, null],
      [432, 5, dropD],
    ].map(([a4, semi, t]) => ({ s, a4, semi, t, r: T.stringHzBand(s, a4 as number, semi as number, t as number[] | null) })),
  ),
  steel: [30, 40, 50, 55, 59, 64, 80].map((m) => ({ m, r: T.steelInharmonicityCents(m) })),
  readings: [
    [440, 0.9, 440, 5, {}],
    [0, 0.1, 440, 5, {}],
    [59, 0.9, 440, 5, { level: 0.3 }],
    [445, 0.27, 440, 5, {}],
    [midiHz(64), 0.9, 440, 5, { guitarTemperament: true, level: 0.5, lock: 0.4, phase: 0.1, clarity: 0.7 }],
    [midiHz(69) * 2 ** (4 / 1200), 0.9, 440, 5, {}],
    [midiHz(69) * 2 ** (12 / 1200), 0.9, 440, 5, {}],
    [midiHz(38), 0.8, 440, 5, { tuning: dropD }],
  ].map(([hz, c, a4, it, extra]) => ({ hz, c, a4, it, extra, r: T.readingFromHz(hz, c, a4, it, extra) })),
  median: [[100, 440, 441, 439, 9000], [], [NaN, -1, 0, 5], [3, 1, 2, 4]].map((v) => ({ v, r: T.medianFilter(v) })),
  smooth: [
    [0, 10, 0.5],
    [NaN, 3, 0.35],
    [2, Infinity, 0.35],
  ].map(([p, n, a]) => ({ p, n, a, r: T.smoothCents(p, n, a) })),
  adaptive: [
    [0, 30, false],
    [0, 2, false],
    [0, 8, false],
    [0, 12, true],
    [0, 4, true],
    [0, 1, true],
  ].map(([p, n, l]) => ({ p, n, l, r: T.smoothCentsAdaptive(p as number, n as number, l as boolean) })),
  history: [
    [[1, 2, 3, 4, 5], 6, 5],
    [[1, 2], 3, 5],
    [[1, 2, 3], 9, 0],
  ].map(([h, v, max]) => ({ h, v, max, r: T.pushHistory(h as number[], v as number, max as number) })),
  parabolic: [
    [1, 2, 1],
    [1, 2, 1.5],
    [0, 0, 0],
    [1, 0.2, 5],
    [3, 1, 0],
  ].map(([a, b, c]) => ({ a, b, c, r: T.parabolicOffset(a, b, c) })),
  fuse: [
    [{ hz: 440, confidence: 0.9 }, { hz: 220, confidence: 0.4 }],
    [{ hz: 220, confidence: 0.4 }, { hz: 440, confidence: 0.9 }],
    [{ hz: 440, confidence: 0.9 }, { hz: 300, confidence: 0.4 }],
    [{ hz: 440, confidence: 0.6 }, { hz: 445, confidence: 0.8 }],
    [{ hz: 440, confidence: 0 }, { hz: 441, confidence: 0 }],
    [{ hz: 0, confidence: 0 }, { hz: 441, confidence: 0.5 }],
    [{ hz: 330, confidence: 0.5 }, { hz: 0, confidence: 0 }],
    [{ hz: 0, confidence: 0.2 }, { hz: 0, confidence: 0.3 }],
  ].map(([y, m]) => ({ y, m, r: T.fusePitchDetectors(y, m) })),
  mic: [
    ['NotAllowedError', 'Permission denied'],
    ['PermissionDeniedError', ''],
    ['NotFoundError', 'Requested device not found'],
    ['DevicesNotFoundError', ''],
    ['NotReadableError', 'Could not start audio source'],
    ['TrackStartError', ''],
    ['SecurityError', ''],
    ['OverconstrainedError', ''],
    ['Error', 'Permission denied by system'],
    ['Error', 'insecure origin'],
    ['TypeError', 'something odd happened'],
    ['', '   '],
    ['', ''],
  ].map(([name, message]) => {
    const err = Object.assign(new Error(message), { name })
    return { name, message, r: T.formatMicPermissionError(err) }
  }),
}

// --- Live tuner: drive startLiveTuner through a fake audio graph and worklet. ---
const posted: Array<{ fftSize: number }> = []
const nodes: Array<{ port: { onmessage: ((e: { data: Float32Array }) => void) | null } }> = []
class FakeCtx {
  sampleRate = 48000
  state = 'running'
  currentTime = 0
  destination = {}
  audioWorklet = { addModule: async () => {} }
  async resume() {}
  createMediaStreamSource() {
    return { connect() {}, disconnect() {} }
  }
  createGain() {
    return { gain: { value: 1 }, connect() {}, disconnect() {} }
  }
  async close() {}
}
class FakeNode {
  port = { onmessage: null, postMessage: (m: { fftSize: number }) => posted.push(m) }
  constructor() {
    nodes.push(this as never)
  }
  connect() {}
  disconnect() {}
}
Object.assign(globalThis, { AudioContext: FakeCtx, AudioWorkletNode: FakeNode })
Object.defineProperty(globalThis, 'navigator', {
  configurable: true,
  value: { mediaDevices: { getUserMedia: async () => ({ getTracks: () => [] }) } },
})

type Step = { hz: number; amp: number; harm?: number[]; noise?: number; action?: Record<string, number | null> }
const plan: Step[] = [
  ...Array.from({ length: 3 }, () => ({ hz: 0, amp: 0 })),
  ...Array.from({ length: 12 }, () => ({ hz: 110, amp: 0.3, harm: guitar })),
  { hz: 0, amp: 0, noise: 0.3 },
  { hz: 0, amp: 0, noise: 0.3 },
  ...Array.from({ length: 6 }, () => ({ hz: 110 * 2 ** (9 / 1200), amp: 0.3, harm: guitar })),
  ...Array.from({ length: 4 }, () => ({ hz: 0, amp: 0 })),
  ...Array.from({ length: 8 }, () => ({ hz: midiHz(47), amp: 0.3, harm: guitar })),
  ...Array.from({ length: 20 }, () => ({ hz: 0, amp: 0 })),
  { hz: midiHz(50), amp: 0.3, harm: guitar, action: { setFocusString: 2 } },
  ...Array.from({ length: 7 }, () => ({ hz: midiHz(50) * 2 ** (-20 / 1200), amp: 0.3, harm: guitar })),
  { hz: midiHz(50), amp: 0.01, harm: guitar, action: { setRmsGate: 0.05 } },
  ...Array.from({ length: 20 }, () => ({ hz: 0, amp: 0, noise: 0.002 })),
  { hz: midiHz(64), amp: 0.3, harm: guitar, action: { setRmsGate: 0.0001, setFocusString: null } },
  ...Array.from({ length: 9 }, () => ({ hz: midiHz(64), amp: 0.3, harm: guitar })),
]
const liveOpts = { a4: 440, inTuneCents: 5, tuning: null }
const readings: unknown[] = []
const stop = await T.startLiveTuner((r: unknown) => readings.push(r), liveOpts)
const node = nodes[0]
let fft = 8192
const steps = plan.map((s, k) => {
  if (s.action) {
    if ('setFocusString' in s.action) stop.setFocusString(s.action.setFocusString)
    if ('setRmsGate' in s.action) stop.setRmsGate(s.action.setRmsGate as number)
  }
  const recipe = steady(s.hz, 48000, fft, s.amp, s.harm ?? [1], s.noise ?? 0, 100 + k)
  const before = readings.length
  node.port.onmessage!({ data: render(recipe) })
  fft = posted.length ? posted[posted.length - 1].fftSize : 8192
  return { action: s.action ?? null, recipe, reading: readings.slice(before), fftAfter: fft }
})
stop()

write('tuner.json.gz', { frames: frameCases, fns, live: { opts: liveOpts, steps } })
