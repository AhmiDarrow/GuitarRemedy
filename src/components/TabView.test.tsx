// @vitest-environment jsdom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { TabView } from './TabView'
import type { TabScore } from '../lib/breakdown'
import * as audio from '../lib/audio'

const mock = vi.hoisted(() => ({ generation: 0, listener: null as null | ((owner: string) => void) }))
vi.mock('../lib/audio', () => ({
  setPlaybackA4: vi.fn(), audioNow: vi.fn(async () => Date.now() / 1000),
  ensureAudio: vi.fn(async () => {}), claimAudioSession: vi.fn(async () => {}),
  releaseAudioSession: vi.fn(), cancelDraw: vi.fn(async () => {}),
  scheduleDraw: vi.fn(async () => {}), playNote: vi.fn(async () => {}),
  stopAllNotes: vi.fn(() => { mock.generation++ }), getPlayGeneration: () => mock.generation,
  onAudioSessionChange: (listener: (owner: string) => void) => { mock.listener = listener; return () => { mock.listener = null } },
}))
let root: Root, host: HTMLDivElement
const score: TabScore = { tempo: 60, timeSig: [4, 4], notes: [
  { time: 0, duration: 1, midi: 60, string: 1, fret: 1 },
  { time: 1, duration: 4, midi: 64, string: 0, fret: 0 },
] }
beforeEach(() => {
  ;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
  vi.useFakeTimers(); vi.setSystemTime(0); vi.clearAllMocks()
  host = document.createElement('div'); document.body.append(host); root = createRoot(host)
})
afterEach(async () => { await act(async () => root.unmount()); host.remove(); vi.useRealTimers() })
async function render() { await act(async () => root.render(<TabView score={score} />)) }
async function click(selector: string) { await act(async () => host.querySelector<HTMLButtonElement>(selector)!.click()) }

it('counts in, schedules sustained notes fully, and stops at the actual end', async () => {
  await render(); await click('[aria-label="Play tab"]')
  expect(audio.playNote).toHaveBeenCalledTimes(6)
  expect(vi.mocked(audio.playNote).mock.calls[4][2]).toBeCloseTo(4.1)
  expect(vi.mocked(audio.playNote).mock.calls[5][1]).toBeCloseTo(3.6)
  await act(async () => vi.advanceTimersByTimeAsync(8000))
  expect(host.querySelector('[aria-label="Stop playback"]')).not.toBeNull()
  await act(async () => vi.advanceTimersByTimeAsync(1200))
  expect(host.querySelector('[aria-label="Play tab"]')).not.toBeNull()
})

it('repeats without repeating the count-in and cancels every future pass on Stop', async () => {
  await render(); await click('input[type="checkbox"]'); await click('[aria-label="Play tab"]')
  await act(async () => vi.advanceTimersByTimeAsync(9050))
  expect(audio.playNote).toHaveBeenCalledTimes(8)
  await click('[aria-label="Stop playback"]')
  await act(async () => vi.advanceTimersByTimeAsync(20000))
  expect(audio.playNote).toHaveBeenCalledTimes(8)
  expect(host.querySelector('[aria-label="Play tab"]')).not.toBeNull()
})

it('shows a recoverable error when audio startup fails', async () => {
  vi.mocked(audio.ensureAudio).mockRejectedValueOnce(new Error('Audio unavailable'))
  await render(); await click('[aria-label="Play tab"]')
  expect(host.querySelector('[role="alert"]')?.textContent).toBe('Audio unavailable')
  expect(host.querySelector('[aria-label="Play tab"]')).not.toBeNull()
})

it('does not stop another audio owner when interrupted or unmounted', async () => {
  await render(); await click('[aria-label="Play tab"]')
  mock.generation++ // another player has taken ownership and stopped our notes
  const stops = vi.mocked(audio.stopAllNotes).mock.calls.length
  await act(async () => mock.listener?.('scale'))
  expect(audio.stopAllNotes).toHaveBeenCalledTimes(stops)
  expect(host.querySelector('[aria-label="Play tab"]')).not.toBeNull()
})

it('cancels an in-flight audio initialization when stopped', async () => {
  let resolve!: () => void
  vi.mocked(audio.ensureAudio).mockImplementationOnce(() => new Promise<void>(r => { resolve = r }))
  await render(); await click('[aria-label="Play tab"]'); await click('[aria-label="Stop playback"]')
  await act(async () => resolve())
  expect(audio.playNote).not.toHaveBeenCalled()
})
