// Stand-in for the `tone` package while gen-synth-plan.ts runs src/lib/audio.ts in Node:
// records what the app schedules instead of making sound (see vite.synth-plan.config.ts).
export const log: { synth: unknown[]; notes: Array<[number, number | string, number | undefined]>; draws: number[] } = {
  synth: [],
  notes: [],
  draws: [],
}

export async function start() {}
export function now() {
  return 0
}
export function getContext() {
  return { rawContext: { state: 'running' } }
}
export function getDestination() {
  return { volume: { value: 0 } }
}
export class Synth {}
export class PolySynth {
  volume = { value: 0 }
  constructor(voice: unknown, options: unknown) {
    log.synth.push({ voice: voice === Synth ? 'Synth' : 'other', options })
  }
  toDestination() {
    return this
  }
  triggerAttackRelease(hz: number, duration: number | string, time?: number) {
    log.notes.push([hz, duration, time])
  }
  releaseAll() {}
  dispose() {}
}
export const Draw = {
  schedule(cb: () => void, time: number) {
    log.draws.push(time)
    cb()
  },
  cancel() {},
}
