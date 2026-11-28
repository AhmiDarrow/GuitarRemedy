import { getLesson } from '../data/curriculum'
import { LIBRARY } from '../data/library'
import { dueLessons, type LessonSession } from '../store/lessonStore'
import type { PracticeFocus } from '../store/practiceStore'
import { tx } from '../i18n/runtime'
import { presentLesson, presentLibraryItem } from '../i18n/present'

export function practicePlan(day: number, minutes: number, focus: PracticeFocus, sessions: Record<number, LessonSession>, favorites: string[], today?: string) {
  const lesson = getLesson(day) ?? getLesson(1)!
  const reviewDay = dueLessons(sessions, today)[0]
  const review = reviewDay ? getLesson(reviewDay) : undefined
  const warmup = Math.max(2, Math.round(minutes * 0.2))
  const learn = Math.round(minutes * 0.5)
  const focusKind = { balanced: 'song', chords: 'progression', rhythm: 'riff', lead: 'scale' }[focus]
  const ranks = { beginner: 0, intermediate: 1, advanced: 2 }
  const candidates = LIBRARY.filter(i => i.kind === focusKind && ranks[i.skill] <= ranks[lesson.skill])
  const item = candidates.find(i => favorites.includes(i.id))
    ?? candidates.find(i => lesson.libraryIds.includes(i.id))
    ?? candidates.find(i => i.skill === lesson.skill)
    ?? candidates[0]
  return [
    { title: review ? tx('Recall: {title}', { title: presentLesson(review).title }) : tx('Tune up & settle in'), minutes: warmup,
      detail: review ? tx('Try the target from memory, then save a fresh self-check.') : tx('Tune each string, then play a few relaxed notes. Listen for a clear, even sound.'),
      to: review ? `/learn/${review.day}` : '/practice', state: review ? undefined : { tool: 'tuner' }, kind: 'Prepare' },
    { title: presentLesson(lesson).title, minutes: learn, detail: tx('Work through one small step. Stop at a comfortable point; a session need not finish a lesson.'), to: `/learn/${lesson.day}`, kind: 'Learn' },
    { title: item ? presentLibraryItem(item).title : tx('Choose a song'), minutes: minutes - warmup - learn,
      detail: tx('Apply the skill slowly. Repeat a short phrase until you can play it comfortably three times.'),
      to: item ? `/library?item=${encodeURIComponent(item.id)}` : '/library', kind: 'Make music' },
  ]
}
