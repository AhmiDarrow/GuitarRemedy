import { expect, it } from 'vitest'
import { practicePlan } from './practicePlan'
import { LIBRARY } from '../data/library'

it('budgets every supported session exactly and links to available material', () => {
  for (const minutes of [10, 20, 30]) for (const focus of ['balanced', 'chords', 'rhythm', 'lead'] as const) {
    const plan = practicePlan(1, minutes, focus, {}, [])
    expect(plan.reduce((sum, p) => sum + p.minutes, 0)).toBe(minutes)
    expect(plan.every(p => p.minutes > 0)).toBe(true)
    expect(plan[0].state).toEqual({ tool: 'tuner' })
    expect(LIBRARY.some(i => plan[2].to.endsWith(`item=${i.id}`))).toBe(true)
  }
})

it('prioritizes overdue recall and an appropriate favorite', () => {
  const song = LIBRARY.find(i => i.kind === 'song' && i.skill === 'beginner')!
  const plan = practicePlan(10, 20, 'balanced', {
    2: { segment: 0, checked: {}, note: '', reviewDue: '2026-09-26' },
    3: { segment: 0, checked: {}, note: '', reviewDue: '2026-09-24' },
  }, [song.id], '2026-09-27')
  expect(plan[0].to).toBe('/learn/3')
  expect(plan[1].to).toBe('/learn/10')
  expect(plan[2].to).toBe(`/library?item=${song.id}`)
})
