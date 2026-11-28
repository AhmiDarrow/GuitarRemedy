import { create } from 'zustand'
import { persist } from 'zustand/middleware'
import { localDate } from './lessonStore'

export type PracticeFocus = 'balanced' | 'chords' | 'rhythm' | 'lead'
export interface PracticeEntry {
  id: string
  date: string
  title: string
  seconds: number
  note: string
}
export interface ActivePractice { title: string; seconds: number; targetMinutes: number }
interface PracticeState {
  minutes: number
  days: number
  focus: PracticeFocus
  entries: PracticeEntry[]
  active: ActivePractice | null
  runningSince: number | null
  configure: (patch: Partial<Pick<PracticeState, 'minutes' | 'days' | 'focus'>>) => void
  start: (title: string, targetMinutes: number) => void
  pause: () => void
  resume: () => void
  checkpoint: () => void
  save: (note: string) => boolean
  discard: () => void
  remove: (id: string) => void
}

export function elapsedSeconds(active: ActivePractice | null, since: number | null, now = Date.now()) {
  return Math.floor((active?.seconds ?? 0) + (since == null ? 0 : Math.max(0, (now - since) / 1000)))
}

export function practiceWeek(entries: PracticeEntry[], now = new Date(), locale?: string) {
  return Array.from({ length: 7 }, (_, i) => {
    const date = new Date(now)
    date.setDate(date.getDate() - 6 + i)
    const key = localDate(date)
    return { date: key, label: date.toLocaleDateString(locale, { weekday: 'short' }),
      seconds: entries.filter(e => e.date === key).reduce((sum, e) => sum + e.seconds, 0) }
  })
}

export const usePracticeStore = create<PracticeState>()(persist((set, get) => ({
  minutes: 20, days: 4, focus: 'balanced', entries: [], active: null, runningSince: null,
  configure: patch => set(s => ({
    minutes: [10, 20, 30].includes(patch.minutes ?? 0) ? patch.minutes! : s.minutes,
    days: Number.isInteger(patch.days) && patch.days! >= 1 && patch.days! <= 7 ? patch.days! : s.days,
    focus: ['balanced', 'chords', 'rhythm', 'lead'].includes(patch.focus ?? '') ? patch.focus! : s.focus,
  })),
  start: (title, targetMinutes) => {
    if (get().active) return
    set({ active: { title: title.slice(0, 160), seconds: 0, targetMinutes: Math.max(1, Math.min(60, targetMinutes || 5)) }, runningSince: Date.now() })
  },
  pause: () => {
    const { active, runningSince } = get()
    if (active) set({ active: { ...active, seconds: active.seconds + (runningSince == null ? 0 : Math.max(0, (Date.now() - runningSince) / 1000)) }, runningSince: null })
  },
  resume: () => { if (get().active && get().runningSince == null) set({ runningSince: Date.now() }) },
  checkpoint: () => {
    const { active, runningSince } = get()
    const now = Date.now()
    if (active && runningSince != null) set({ active: { ...active, seconds: active.seconds + Math.max(0, (now - runningSince) / 1000) }, runningSince: now })
  },
  save: note => {
    const { active, runningSince } = get()
    const seconds = elapsedSeconds(active, runningSince)
    if (!active || seconds < 60) return false
    set(s => ({ entries: [{ id: crypto.randomUUID(), date: localDate(), title: active.title,
      seconds, note: note.trim().slice(0, 500) }, ...s.entries], active: null, runningSince: null }))
    return true
  },
  discard: () => set({ active: null, runningSince: null }),
  remove: id => set(s => ({ entries: s.entries.filter(e => e.id !== id) })),
}), {
  name: 'guitar-remedy-practice-v1',
  // A restored timer is always paused; time with the app closed is never credited.
  partialize: s => ({ minutes: s.minutes, days: s.days, focus: s.focus, entries: s.entries, active: s.active }),
}))
