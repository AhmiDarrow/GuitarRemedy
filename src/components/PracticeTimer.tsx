import { useEffect, useState } from 'react'
import { elapsedSeconds, usePracticeStore } from '../store/practiceStore'
import { useAppStore } from '../store/appStore'
import { useI18n } from '../i18n/useI18n'

export function PracticeTimer() {
  const { active, runningSince, pause, resume, save, discard, checkpoint } = usePracticeStore()
  const { tx } = useI18n()
  const [now, setNow] = useState(Date.now())
  const [note, setNote] = useState('')
  const [saved, setSaved] = useState(false)
  useEffect(() => {
    const id = window.setInterval(() => { checkpoint(); setNow(Date.now()) }, 1000)
    const hide = () => { if (document.hidden) pause() }
    const unload = () => pause()
    document.addEventListener('visibilitychange', hide)
    window.addEventListener('pagehide', unload)
    return () => { window.clearInterval(id); document.removeEventListener('visibilitychange', hide); window.removeEventListener('pagehide', unload); pause() }
  }, [pause, checkpoint])
  useEffect(() => { if (active) setSaved(false) }, [!!active])
  if (!active) return saved ? <div className="practice-timer" role="status"><span>{tx('Practice saved to your journal.')}</span><button className="btn-ghost" onClick={() => setSaved(false)}>{tx('Dismiss')}</button></div> : null
  const elapsed = elapsedSeconds(active, runningSince, now)
  const reached = elapsed >= active.targetMinutes * 60
  return <aside className="practice-timer" aria-label={tx('Practice timer')}>
    <div className="flex flex-wrap items-center gap-3 justify-between"><div className="min-w-0"><p className="text-xs text-mint">{runningSince == null ? tx('Paused') : reached ? tx('Time target reached · finish when ready') : tx('Focused practice')}</p><p className="text-sm font-medium truncate max-w-[260px]">{active.title}</p></div>
      <span className="font-mono text-2xl tabular-nums" aria-label={tx('{m} minutes {s} seconds', { m: Math.floor(elapsed / 60), s: elapsed % 60 })}>{String(Math.floor(elapsed / 60)).padStart(2, '0')}:{String(elapsed % 60).padStart(2, '0')}</span>
      <button className="btn-secondary" onClick={() => { setNow(Date.now()); runningSince == null ? resume() : pause() }}>{runningSince == null ? tx('Resume') : tx('Pause')}</button>
    </div>
    <details className="mt-2"><summary className="text-sm text-mint cursor-pointer">{tx('Finish & save practice')}</summary><div className="mt-2 space-y-2">
      <label className="block text-xs">{tx('What improved? What needs another try?')}<textarea className="coach-note mt-1" rows={2} value={note} maxLength={500} onChange={e => setNote(e.target.value)} /></label>
      <div className="flex flex-wrap gap-2"><button className="btn-primary" disabled={elapsed < 60} onClick={() => { if (save(note)) { useAppStore.getState().recordPractice(); setNote(''); setSaved(true) } }}>{tx('Save practice')}</button><button className="btn-ghost" onClick={() => { discard(); setNote('') }}>{tx('Discard timer')}</button></div>
      {elapsed < 60 && <p className="text-xs text-[var(--text-muted)]">{tx('Practice for at least one minute before saving.')}</p>}
    </div></details>
  </aside>
}
