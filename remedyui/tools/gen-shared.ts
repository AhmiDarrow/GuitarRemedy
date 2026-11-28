// Shared by the audio fixture generators (gen-tuner, gen-audio-to-midi, gen-basic-pitch,
// gen-synth-plan): deterministic test signals (the Rust tests render the same recipes, see
// core/tests/common/audio.rs), compact array summaries, and gzipped JSON output.
import { mkdirSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { gzipSync } from 'node:zlib'

export const here = dirname(fileURLToPath(import.meta.url))
export const repo = join(here, '..', '..')
export const src = join(repo, 'src')
const fixtures = join(here, '..', 'core', 'tests', 'fixtures')

/** A plucked note: attack, gentle decay, short release; harmonic amplitudes in `harm`. */
export type ToneSpec = { hz: number; start: number; dur: number; amp: number; harm: number[] }
export type Recipe = {
  sr: number
  seconds: number
  /** Exact sample count (default floor(seconds × sr)). */
  n?: number
  notes: ToneSpec[]
  clicks?: { every: number; len: number; amp: number }
  noise?: { amp: number; seed: number }
}

/** 32-bit LCG (Numerical Recipes constants), values in [0, 1). */
export class Lcg {
  s: number
  constructor(seed: number) {
    this.s = seed >>> 0
  }
  next(): number {
    this.s = (Math.imul(this.s, 1664525) + 1013904223) >>> 0
    return this.s / 4294967296
  }
}

export function render(r: Recipe): Float32Array {
  const n = r.n ?? Math.floor(r.seconds * r.sr)
  const out = new Float32Array(n)
  const rng = r.noise ? new Lcg(r.noise.seed) : null
  for (let i = 0; i < n; i++) {
    let v = 0
    for (const note of r.notes) {
      const t = i / r.sr - note.start
      if (t < 0 || t >= note.dur) continue
      const env = Math.min(1, t * 60) * Math.exp(-t * 2) * Math.min(1, (note.dur - t) * 30)
      for (let h = 0; h < note.harm.length; h++) {
        v += note.amp * env * note.harm[h] * Math.sin(2 * Math.PI * note.hz * (h + 1) * t)
      }
    }
    if (r.clicks) {
      const k = i % r.clicks.every
      if (k < r.clicks.len) v += r.clicks.amp * (1 - k / r.clicks.len)
    }
    if (rng && r.noise) v += r.noise.amp * (rng.next() * 2 - 1)
    out[i] = v
  }
  return out
}

/** Length, sum, sum of squares, peak and 64 evenly spaced values. */
export function stats(a: ArrayLike<number>) {
  let sum = 0
  let sumSq = 0
  let absMax = 0
  for (let i = 0; i < a.length; i++) {
    sum += a[i]
    sumSq += a[i] * a[i]
    absMax = Math.max(absMax, Math.abs(a[i]))
  }
  const picks: number[] = []
  if (a.length > 0) for (let k = 0; k < 64; k++) picks.push(a[Math.floor((k * (a.length - 1)) / 63)])
  return { len: a.length, sum, sumSq, absMax, picks }
}

export const midiHz = (m: number) => 440 * 2 ** ((m - 69) / 12)

export function write(name: string, value: unknown) {
  mkdirSync(fixtures, { recursive: true })
  // JSON has no NaN/Infinity: those go as strings.
  const text = JSON.stringify(value, (_k, v) =>
    typeof v === 'number' && !Number.isFinite(v) ? String(v) : v instanceof Float32Array ? Array.from(v) : v,
  )
  const gz = gzipSync(Buffer.from(text))
  writeFileSync(join(fixtures, name), gz)
  console.log(`${name}: ${(gz.length / 1024).toFixed(0)} KiB (${(text.length / 1024).toFixed(0)} KiB JSON)`)
}
