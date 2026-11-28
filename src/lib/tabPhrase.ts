import type { TabScore } from './breakdown'

/** Select inclusive attack columns; chord tones at one onset stay together. */
export function tabPhrase(columns: TabScore['notes'][], start: number, end: number) {
  if (!columns.length) return { columns: [], first: 0, beats: 0 }
  const first = Math.max(0, Math.min(columns.length - 1, Math.floor(start) || 0))
  const last = Math.max(first, Math.min(columns.length - 1, Math.floor(end) || 0))
  const selected = columns.slice(first, last + 1)
  const base = selected[0][0].time
  const tail = Math.max(...selected.flat().map(n => n.time + Math.max(0.125, n.duration || 1)))
  const boundary = columns[last + 1]?.[0].time
  return { columns: selected, first, beats: Math.max(0.125, (boundary ?? tail) - base) }
}
