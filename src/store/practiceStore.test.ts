// @vitest-environment jsdom
import { beforeEach, afterEach, expect, it, vi } from 'vitest'
import { elapsedSeconds, practiceWeek, usePracticeStore } from './practiceStore'

beforeEach(() => {
  vi.useFakeTimers()
  vi.setSystemTime(new Date(2026, 8, 27, 12))
  usePracticeStore.setState({ minutes: 20, days: 4, focus: 'balanced', entries: [], active: null, runningSince: null })
})
afterEach(() => vi.useRealTimers())

it('counts active time, excludes pauses, and saves exactly once', () => {
  const s = usePracticeStore.getState()
  s.start('Chord changes', 5)
  vi.advanceTimersByTime(30500)
  s.pause()
  vi.advanceTimersByTime(600000)
  s.resume()
  vi.advanceTimersByTime(30500)
  expect(s.save('  Clear changes  ')).toBe(true)
  expect(s.save('duplicate')).toBe(false)
  expect(usePracticeStore.getState().entries).toEqual([expect.objectContaining({ seconds: 61, note: 'Clear changes', date: '2026-09-27' })])
})

it('preserves fractional seconds across checkpoints and refuses empty sessions', () => {
  const s = usePracticeStore.getState()
  s.start('Timing', 2)
  for (let i = 0; i < 80; i++) { vi.advanceTimersByTime(750); s.pause(); s.resume() }
  expect(elapsedSeconds(usePracticeStore.getState().active, usePracticeStore.getState().runningSince)).toBe(60)
  expect(s.save('')).toBe(true)
  s.start('Too short', 2)
  expect(s.save('')).toBe(false)
  expect(usePracticeStore.getState().active?.title).toBe('Too short')
})

it('does not replace an unfinished timer, and restores it paused', async () => {
  const s = usePracticeStore.getState()
  s.start('Keep me', 5)
  vi.advanceTimersByTime(20000)
  s.pause()
  s.start('Replacement', 5)
  expect(usePracticeStore.getState().active?.title).toBe('Keep me')
  s.resume()
  const persisted = JSON.parse(localStorage.getItem('guitar-remedy-practice-v1')!)
  expect(persisted.state.runningSince).toBeUndefined()
  // Simulate a fresh store's defaults before hydration without overwriting storage.
  usePracticeStore.setState({ active: null, runningSince: null })
  localStorage.setItem('guitar-remedy-practice-v1', JSON.stringify(persisted))
  await usePracticeStore.persist.rehydrate()
  expect(usePracticeStore.getState().runningSince).toBeNull()
  expect(usePracticeStore.getState().active?.seconds).toBe(20)
})

it('groups local calendar dates over month boundaries without counting older sessions', () => {
  const entries = [
    { id: '1', date: '2026-02-28', title: 'A', seconds: 90, note: '' },
    { id: '2', date: '2026-02-28', title: 'B', seconds: 30, note: '' },
    { id: '3', date: '2026-02-20', title: 'Old', seconds: 999, note: '' },
  ]
  const week = practiceWeek(entries, new Date(2026, 2, 1, 0, 1))
  expect(week.map(d => d.date)).toEqual(['2026-02-23', '2026-02-24', '2026-02-25', '2026-02-26', '2026-02-27', '2026-02-28', '2026-03-01'])
  expect(week.reduce((sum, d) => sum + d.seconds, 0)).toBe(120)
})

it('rejects invalid goals and permits deleting a mistaken log', () => {
  const s = usePracticeStore.getState()
  s.configure({ minutes: Infinity, days: 8 })
  expect(usePracticeStore.getState().minutes).toBe(20)
  expect(usePracticeStore.getState().days).toBe(4)
  s.start('A', 5); vi.advanceTimersByTime(60000); s.save('')
  s.remove(usePracticeStore.getState().entries[0].id)
  expect(usePracticeStore.getState().entries).toEqual([])
})
