import { expect, it } from 'vitest'
import { tabPhrase } from './tabPhrase'
const note = (time: number, duration: number, midi = 60) => ({ time, duration, midi, string: 0, fret: 0 })
it('keeps chord tones together and preserves the rest up to the next attack', () => {
  const columns = [[note(0, 1), note(0, 1, 64)], [note(4, 1)], [note(6, 3)]]
  expect(tabPhrase(columns, 0, 0)).toEqual({ columns: [columns[0]], first: 0, beats: 4 })
  expect(tabPhrase(columns, 1, 2).beats).toBe(5)
})
it('lets a final sustained note finish and clips selection boundaries safely', () => {
  const columns = [[note(0, 1)], [note(1, 4)]]
  expect(tabPhrase(columns, -5, 999).beats).toBe(5)
  expect(tabPhrase(columns, 1, 0)).toEqual({ columns: [columns[1]], first: 1, beats: 4 })
  expect(tabPhrase([], 0, 0).beats).toBe(0)
})
