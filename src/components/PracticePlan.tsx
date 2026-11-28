import { Link, useNavigate } from 'react-router-dom'
import { ArrowRight, Clock3, Target } from 'lucide-react'
import { useAppStore } from '../store/appStore'
import { useLessonStore } from '../store/lessonStore'
import { practiceWeek, usePracticeStore, type PracticeFocus } from '../store/practiceStore'
import { practicePlan } from '../lib/practicePlan'
import { useI18n } from '../i18n/useI18n'

export function PracticePreferences() {
  const { minutes, days, focus, configure } = usePracticeStore()
  const { tx } = useI18n()
  return <div className="grid sm:grid-cols-3 gap-3">
    <label className="text-sm">{tx('Daily time')}<select className="input mt-1" value={minutes} onChange={e => configure({ minutes: Number(e.target.value) })}>{[10, 20, 30].map(n => <option key={n} value={n}>{tx('{n} minutes', { n })}</option>)}</select></label>
    <label className="text-sm">{tx('Days per week')}<select className="input mt-1" value={days} onChange={e => configure({ days: Number(e.target.value) })}>{[1, 2, 3, 4, 5, 6, 7].map(n => <option key={n} value={n}>{n === 1 ? tx('1 day') : tx('{n} days', { n })}</option>)}</select></label>
    <label className="text-sm">{tx('Musical focus')}<select className="input mt-1" value={focus} onChange={e => configure({ focus: e.target.value as PracticeFocus })}><option value="balanced">{tx('A little of everything')}</option><option value="chords">{tx('Chords & changes')}</option><option value="rhythm">{tx('Rhythm & riffs')}</option><option value="lead">{tx('Scales & lead')}</option></select></label>
  </div>
}

export function PracticePlan() {
  const day = useAppStore(s => s.currentDay)
  const favorites = useAppStore(s => s.favorites)
  const sessions = useLessonStore(s => s.sessions)
  const { minutes, focus, active, start } = usePracticeStore()
  const navigate = useNavigate()
  const { tx } = useI18n()
  const plan = practicePlan(day, minutes, focus, sessions, favorites)
  return <section className="coach-card space-y-5" aria-labelledby="daily-plan">
    <div className="flex flex-wrap justify-between items-start gap-3"><div><p className="coach-eyebrow">{tx('A little structure. Room to explore.')}</p><h2 id="daily-plan" className="font-display text-2xl font-semibold mt-1">{tx('Your {n}-minute practice', { n: minutes })}</h2></div><Target className="text-mint w-6 h-6" /></div>
    <p className="text-sm text-[var(--text-muted)]">{tx('Start with recall, build one skill, then make music. The timer follows you between pages and pauses when the app is hidden.')}</p>
    <details className="lesson-disclosure"><summary>{tx('Adjust my practice plan')}</summary><div className="mt-3"><PracticePreferences /></div></details>
    <ol className="grid lg:grid-cols-3 gap-3">{plan.map((item, i) => <li key={item.kind} className="practice-plan-item">
      <div className="flex justify-between text-xs text-mint"><span>{i + 1}. {tx(item.kind)}</span><span className="flex items-center gap-1"><Clock3 className="w-3 h-3" />{tx('{n} min', { n: item.minutes })}</span></div>
      <h3 className="font-semibold mt-3">{item.title}</h3><p className="text-sm text-[var(--text-muted)] mt-2 flex-1">{item.detail}</p>
      <button className="btn-secondary mt-4" type="button" disabled={!!active} onClick={() => { start(item.title, item.minutes); navigate(item.to, { state: item.state }) }}>{[tx('Start warm-up'), tx('Start lesson'), tx('Start music')][i]}<ArrowRight className="w-4 h-4" /></button>
      <Link className="text-xs text-mint underline underline-offset-4 mt-3" to={item.to} state={item.state}>{tx('Open without timer')}</Link>
    </li>)}</ol>
    {active && <p className="text-sm text-mint">{tx('A practice timer is already open. Save or discard it before starting another.')}</p>}
    <Link className="text-sm text-mint underline underline-offset-4" to="/profile#practice-journal">{tx('See your practice journal')}</Link>
  </section>
}

export function PracticeJournal() {
  const { entries, minutes, days, remove } = usePracticeStore()
  const { tx, locale } = useI18n()
  const week = practiceWeek(entries, new Date(), locale)
  const completedDays = week.filter(d => d.seconds >= minutes * 60).length
  const total = Math.floor(week.reduce((sum, d) => sum + d.seconds, 0) / 60)
  return <section id="practice-journal" className="coach-card space-y-4 scroll-mt-24" aria-labelledby="journal-heading">
    <div><p className="coach-eyebrow">{tx('Your practice journal')}</p><h2 id="journal-heading" className="text-xl font-semibold mt-1">{tx('{n} minutes in the last 7 days', { n: total })}</h2><p className="text-sm text-[var(--text-muted)] mt-2">{tx('{done} of {goal} goal days · {n} minutes makes a goal day. This journal counts saved timer sessions; lesson self-checks stay in your lesson history.', { done: completedDays, goal: days, n: minutes })}</p></div>
    <div className="grid grid-cols-7 gap-1" aria-label={tx('Last seven days of timed practice')}>{week.map(d => <div key={d.date} className={`practice-day ${d.seconds >= minutes * 60 ? 'is-complete' : ''}`} title={d.date}><span>{d.label}</span><strong>{Math.floor(d.seconds / 60)}</strong><span>{tx('min')}</span></div>)}</div>
    <details className="lesson-disclosure"><summary>{tx('Practice goals')}</summary><PracticePreferences /></details>
    {entries.length === 0 ? <p className="text-sm text-[var(--text-muted)]">{tx('Your first saved practice will appear here.')} <Link className="text-mint underline" to="/">{tx('Start from your daily plan.')}</Link></p> : <ul className="space-y-3">{entries.slice(0, 10).map(e => <li key={e.id} className="coach-recall">
      <div className="flex justify-between gap-3"><div><p className="font-medium text-sm">{e.title}</p><p className="text-xs text-[var(--text-muted)] mt-1">{e.date} · {tx('{n} min', { n: Math.floor(e.seconds / 60) })}</p></div><button className="btn-ghost text-xs" aria-label={tx('Delete practice entry: {title} on {date}', { title: e.title, date: e.date })} onClick={() => remove(e.id)}>{tx('Delete')}</button></div>{e.note && <p className="text-sm mt-2 whitespace-pre-wrap">{e.note}</p>}
    </li>)}</ul>}
  </section>
}
