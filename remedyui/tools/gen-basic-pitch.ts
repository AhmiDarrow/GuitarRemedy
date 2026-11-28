// Runs the shipped Basic Pitch path (TensorFlow.js + @spotify/basic-pitch, through
// src/lib/basicPitchAssist.ts and pcmToMidiAsync in src/lib/audioToMidi.ts) on deterministic
// signals and writes the model activations and notes to
// core/tests/fixtures/basic_pitch.json.gz for core/tests/basic_pitch.rs.
// Run from the repo root: npx vite-node remedyui/tools/gen-basic-pitch.ts
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { type Recipe, type ToneSpec, midiHz, render, repo, src, write } from './gen-shared'

// Serve /models/… from public/, as Vite does for the web app.
const realFetch = globalThis.fetch
globalThis.fetch = (async (url: string | URL, init?: RequestInit) => {
  const u = String(url)
  if (u.startsWith('/models/')) return new Response(readFileSync(join(repo, 'public', u)))
  return realFetch(url, init)
}) as typeof fetch

const B = await import(join(src, 'lib', 'basicPitchAssist.ts'))
const A = await import(join(src, 'lib', 'audioToMidi.ts'))
const BP = await import('@spotify/basic-pitch')

const pluck = [1, 0.5, 0.3, 0.15]
const tone = (m: number, start: number, dur: number, amp = 0.3, harm = pluck): ToneSpec => ({ hz: midiHz(m), start, dur, amp, harm })
const recipes: Record<string, Recipe> = {
  // Two model windows: notes, a chord and noise.
  short: {
    sr: 22050,
    seconds: 1.8,
    notes: [tone(64, 0.05, 0.4), tone(67, 0.5, 0.4), ...[55, 59, 62].map((m) => tone(m, 0.95, 0.8, 0.2))],
    noise: { amp: 0.003, seed: 4 },
  },
  // Melody over chords at 44.1 kHz (resampled to 22.05 kHz).
  song: {
    sr: 44100,
    seconds: 6,
    notes: [
      ...[69, 71, 72, 74, 76, 74, 72, 71, 69, 67, 69, 72, 76, 79, 76, 72].map((m, i) => tone(m, 0.1 + i * 0.36, 0.33, 0.28)),
      ...[
        [45, 52, 57],
        [45, 52, 57],
        [41, 48, 53],
        [43, 50, 55],
      ].flatMap((ch, i) => ch.map((m) => tone(m, i * 1.5, 1.45, 0.15, [1, 0.4]))),
    ],
    clicks: { every: 22050, len: 300, amp: 0.5 },
    noise: { amp: 0.008, seed: 21 },
  },
  tiny: { sr: 22050, seconds: 0, n: 200, notes: [tone(69, 0, 1)] },
}
const pcm: Record<string, Float32Array> = Object.fromEntries(Object.entries(recipes).map(([k, r]) => [k, render(r)]))

// Raw activations of the short clip, exactly as runBasicPitchOnPcm collects them.
const model = await B.getBasicPitch()
const frames: number[][] = []
const onsets: number[][] = []
const contours: number[][] = []
const percents: number[] = []
await model.evaluateModel(
  pcm.short,
  (f: number[][], o: number[][], c: number[][]) => {
    frames.push(...f)
    onsets.push(...o)
    contours.push(...c)
  },
  (p: number) => percents.push(p),
)
const f32 = (rows: number[][]) => Buffer.from(new Float32Array(rows.flat()).buffer).toString('base64')
const activations = { frames: f32(frames), onsets: f32(onsets), contours: f32(contours), rows: frames.length, percents }

// Note decoding on those activations with other settings than the app's.
const copy = (m: number[][]) => m.map((r) => r.slice())
const decode = [
  [0.5, 0.3, 5, true, 1200, 70, true],
  [0.3, 0.2, 3, false, null, null, true],
  [0.6, 0.4, 8, true, 900, 100, false],
].map(([on, fr, len, infer, max, min, melodia]) => ({
  args: [on, fr, len, infer, max, min, melodia],
  r: BP.noteFramesToTime(
    BP.outputToNotesPoly(copy(frames), copy(onsets), on, fr, len, infer, max, min, melodia),
  ).map((n: { startTimeSeconds: number; durationSeconds: number; pitchMidi: number; amplitude: number }) => ({
    startTimeSeconds: n.startTimeSeconds,
    durationSeconds: n.durationSeconds,
    pitchMidi: n.pitchMidi,
    amplitude: n.amplitude,
  })),
}))

const raw = await B.runBasicPitchOnPcm(pcm.song, recipes.song.sr)
const notes = [
  [100, 440],
  [132, 432],
].map(([tempoBpm, a4]) => ({ tempoBpm, a4 }))
const fromBp = []
for (const o of notes) fromBp.push({ ...o, r: await B.notesFromBasicPitch(pcm.song, recipes.song.sr, o) })
let tinyError = ''
try {
  await B.notesFromBasicPitch(pcm.tiny, 22050, {})
} catch (e) {
  tinyError = e instanceof Error ? e.message : String(e)
}

// Full conversions with the engine race.
const convert = async (name: string, opts: Record<string, unknown>) => {
  const progress: Array<[number, string]> = []
  const r = await A.pcmToMidiAsync(pcm[name], recipes[name].sr, { ...opts, onProgress: (p: number, m: string) => progress.push([p, m]) })
  return {
    name,
    opts,
    notes: r.notes,
    tempoBpm: r.tempoBpm,
    detectedTempoBpm: r.detectedTempoBpm,
    durationSec: r.durationSec,
    analyzedSec: r.analyzedSec,
    warnings: r.warnings,
    progress,
  }
}
const pipelines = [
  await convert('song', {}),
  await convert('song', { pitchEngine: 'basic-pitch', voiceMode: 'mono', swing: 'light', a4: 432, maxSec: 4 }),
  await convert('song', { pitchEngine: 'auto', voiceMode: 'multi', tempoBpm: 120, drumGate: false }),
  await convert('short', { pitchEngine: 'basic-pitch', skipHpss: true }),
  await convert('tiny', { pitchEngine: 'basic-pitch' }),
  await convert('short', { pitchEngine: 'autocorr' }),
]

write('basic_pitch.json.gz', { recipes, activations, decode, raw, fromBp, tinyError, pipelines })
