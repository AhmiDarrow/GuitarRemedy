import { useEffect, useMemo, useRef, useState } from 'react'
import clsx from 'clsx'
import type { TabScore } from '../lib/breakdown'
import { beatDurationSec, openMidiHighToLow } from '../lib/tabScore'
import {
  audioNow,
  cancelDraw,
  claimAudioSession,
  ensureAudio,
  getPlayGeneration,
  onAudioSessionChange,
  playNote,
  releaseAudioSession,
  scheduleDraw,
  stopAllNotes,
} from '../lib/audio'
import { useAppStore } from '../store/appStore'
import { Play, RotateCcw, Gauge, Square } from 'lucide-react'
import { useI18n } from '../i18n/useI18n'
import { tabPhrase } from '../lib/tabPhrase'

type Props = {
  score: TabScore
  className?: string
  title?: string
  /** Bump or change to force-stop (e.g. library item switch). */
  stopToken?: string | number | null
  /** Notify parent when play/stop changes (library auto-stop coordination). */
  onPlayingChange?: (playing: boolean) => void
}

function groupByTime(notes: TabScore['notes']) {
  const map = new Map<number, typeof notes>()
  for (const n of notes) {
    const t = Math.round(n.time * 1000)
    const list = map.get(t) ?? []
    list.push(n)
    map.set(t, list)
  }
  return [...map.entries()]
    .sort((a, b) => a[0] - b[0])
    .map(([, v]) => v)
}

export function TabView({ score, className, title, stopToken, onPlayingChange }: Props) {
  const { tx } = useI18n()
  const [rangeStart, setRangeStart] = useState(1)
  const [rangeEnd, setRangeEnd] = useState(0)
  const [repeat, setRepeat] = useState(false)
  const [countIn, setCountIn] = useState(true)
  const [error, setError] = useState('')
  const [lap, setLap] = useState(0)
  const generationRef = useRef(-1)
  const tabScroll = useRef<HTMLDivElement>(null)
  const [speed, setSpeed] = useState(1)
  const [playing, setPlaying] = useState(false)
  const [cursor, setCursor] = useState(-1)
  const stopRef = useRef(false)
  const runIdRef = useRef(0)
  const endTimerRef = useRef<number | null>(null)
  const onPlayingChangeRef = useRef(onPlayingChange)
  onPlayingChangeRef.current = onPlayingChange
  // Subscribe to tuning fields so open-string fallbacks refresh when Profile changes.
  const tuningName = useAppStore((s) => s.tuningName)
  const customTuning = useAppStore((s) => s.customTuning)
  const getTuning = useAppStore((s) => s.getTuning)
  const a4 = useAppStore((s) => s.a4)
  const openMidi = useMemo(
    () => openMidiHighToLow(getTuning()),
    // eslint-disable-next-line react-hooks/exhaustive-deps -- getTuning closes over tuningName/customTuning
    [tuningName, customTuning, score],
  )

  const columns = useMemo(() => groupByTime(score.notes), [score.notes])
  const strings = score.strings || 6
  const tempo = score.tempo || 100

  const setPlayingState = (next: boolean) => {
    setPlaying(next)
    onPlayingChangeRef.current?.(next)
  }

  const clearEndTimer = () => {
    if (endTimerRef.current != null) {
      window.clearTimeout(endTimerRef.current)
      endTimerRef.current = null
    }
  }

  const stop = () => {
    stopRef.current = true
    runIdRef.current += 1
    clearEndTimer()
    if (generationRef.current === getPlayGeneration()) {
      void cancelDraw(0)
      stopAllNotes()
      releaseAudioSession('tabs')
    }
    generationRef.current = -1
    setPlayingState(false)
    setCursor(-1)
  }

  // Stop if the score changes mid-play
  useEffect(() => {
    stop()
    setRangeStart(1)
    setRangeEnd(0)
    setLap(0)
    setError('')
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [score])

  // Parent-driven stop (library item switch)
  useEffect(() => {
    if (stopToken === undefined || stopToken === null) return
    stop()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [stopToken])

  useEffect(() => () => stop(), [])

  useEffect(() => {
    const hide = () => { if (document.hidden) stop() }
    document.addEventListener('visibilitychange', hide)
    const unsubscribe = onAudioSessionChange(owner => {
      if (owner !== 'tabs' && !stopRef.current) stop()
    })
    return () => { document.removeEventListener('visibilitychange', hide); unsubscribe() }
  }, [])

  useEffect(() => {
    const cell = tabScroll.current?.querySelector<HTMLElement>(`[data-column="${cursor}"]`)
    if (cell && tabScroll.current) {
      const viewport = tabScroll.current
      const left = cell.getBoundingClientRect().left - viewport.getBoundingClientRect().left
      if (left < 35 || left > viewport.clientWidth - 50) viewport.scrollLeft += left - viewport.clientWidth / 3
    }
  }, [cursor])

  const play = async () => {
    if (playing || columns.length === 0) return
    stopAllNotes()
    generationRef.current = getPlayGeneration()
    stopRef.current = false
    const runId = ++runIdRef.current
    const valid = () => !stopRef.current && runId === runIdRef.current && generationRef.current === getPlayGeneration()
    clearEndTimer()
    setError('')
    setLap(0)
    setPlayingState(true)
    try {
      await claimAudioSession('tabs')
      if (stopRef.current || runId !== runIdRef.current) return
      generationRef.current = getPlayGeneration()
      await ensureAudio()
      const t0 = await audioNow()
      if (!valid()) return
      const opens = openMidiHighToLow(getTuning())
      const secPerBeat = beatDurationSec(tempo, speed)
      const phrase = tabPhrase(columns, rangeStart - 1, (rangeEnd || columns.length) - 1)
      const base = phrase.columns[0][0].time
      const leadBeats = countIn ? Math.max(1, Math.min(12, score.timeSig?.[0] || 4)) : 0
      // Count-in tones share the tab synth, so Stop cancels them immediately too.
      for (let beat = 0; beat < leadBeats; beat++) {
        await playNote(beat === 0 ? 88 : 81, 0.04, t0 + 0.1 + beat * secPerBeat, { a4 })
        if (!valid()) return
      }
      const cycleSeconds = phrase.beats * secPerBeat
      const scheduleCycle = async (at: number, pass: number) => {
        if (!valid()) { if (runId === runIdRef.current) stop(); return }
        setLap(pass)
        for (let i = 0; i < phrase.columns.length; i++) {
          const col = phrase.columns[i]
          const offset = col[0].time - base
          const when = at + offset * secPerBeat
          await scheduleDraw(() => { if (valid()) setCursor(phrase.first + i) }, when)
          for (const n of col) {
            if (!valid()) return
            const midi = typeof n.midi === 'number' && n.midi > 0 ? n.midi : (opens[n.string] ?? 64) + n.fret
            const duration = Math.min(n.duration || 1, phrase.beats - offset) * secPerBeat * 0.9
            await playNote(midi, Math.max(0.05, duration), when, { a4 })
          }
        }
        if (!valid()) return
        const endAt = at + cycleSeconds
        const now = await audioNow()
        if (!valid()) return
        endTimerRef.current = window.setTimeout(() => {
          if (!valid()) { if (runId === runIdRef.current) stop(); return }
          if (repeat) void scheduleCycle(endAt, pass + 1).catch(fail)
          else stop()
        }, Math.max(0, (endAt - now - (repeat ? Math.min(0.1, cycleSeconds / 2) : 0)) * 1000))
      }
      const fail = (reason: unknown) => {
        if (runId !== runIdRef.current) return
        stop()
        setError(reason instanceof Error ? reason.message : tx('Playback could not start. Try again.'))
      }
      await scheduleCycle(t0 + 0.1 + leadBeats * secPerBeat, 1)
    } catch (reason) {
      if (runId !== runIdRef.current) return
      stop()
      setError(reason instanceof Error ? reason.message : tx('Playback could not start. Try again.'))
    }
  }

  const toggle = () => {
    if (playing) stop()
    else void play()
  }

  const articulationName = (a?: string) => {
    if (a === 'bend') return tx('bend')
    if (a === 'slide') return tx('slide')
    if (a === 'hammer') return tx('hammer')
    if (a === 'pull') return tx('pull')
    return a ?? ''
  }

  return (
    <div className={clsx('card overflow-hidden', className)}>
      <div className="flex flex-wrap items-center gap-3 px-4 py-3 border-b border-[var(--border)] bg-[var(--bg-elevated)]/50">
        <div className="font-display font-semibold text-sm flex-1 min-w-0 break-words">
          {title || score.title || tx('Tablature')}
        </div>
        <div className="flex items-center gap-2">
          <Gauge className="w-3.5 h-3.5 text-[var(--text-muted)]" />
          <input
            type="range"
            min={0.25}
            max={1.5}
            step={0.05}
            value={speed}
            onChange={(e) => setSpeed(Number(e.target.value))}
            className="w-24 accent-mint"
            aria-label={tx('Playback speed')}
            disabled={playing}
          />
          <span className="text-xs font-mono text-[var(--text-muted)] w-10">
            {tx('{pct}%', { pct: Math.round(speed * 100) })}
          </span>
        </div>
        <button
          type="button"
          className="btn-secondary !py-1.5 !px-3 text-xs"
          onClick={() => void toggle()}
          disabled={columns.length === 0}
          aria-label={playing ? tx('Stop playback') : tx('Play tab')}
        >
          {playing ? <Square className="w-3.5 h-3.5" /> : <Play className="w-3.5 h-3.5" />}
          {playing ? tx('Stop') : tx('Play')}
        </button>
        <button
          type="button"
          className="btn-ghost !py-1.5 !px-2"
          onClick={stop}
          aria-label={tx('Reset')}
        >
          <RotateCcw className="w-3.5 h-3.5" />
        </button>
      </div>

      <div className="px-4 py-3 border-b border-[var(--border)] space-y-3">
        <p className="text-xs text-[var(--text-muted)]">{tx('Practice a phrase: choose its first and last hit. A hit is one note or chord attack.')}</p>
        <div className="flex flex-wrap items-end gap-3">
          <label className="text-xs">{tx('First hit')}<input className="input mt-1 !w-20" type="number" min={1} max={rangeEnd || columns.length || 1} value={rangeStart} disabled={playing || !columns.length} onChange={e => setRangeStart(Math.max(1, Math.min(rangeEnd || columns.length, Math.floor(Number(e.target.value)) || 1)))} /></label>
          <label className="text-xs">{tx('Last hit')}<input className="input mt-1 !w-20" type="number" min={rangeStart} max={columns.length || 1} value={rangeEnd || columns.length || 1} disabled={playing || !columns.length} onChange={e => setRangeEnd(Math.max(rangeStart, Math.min(columns.length, Math.floor(Number(e.target.value)) || columns.length)))} /></label>
          <label className="flex items-center gap-2 text-sm min-h-11"><input type="checkbox" checked={repeat} disabled={playing} onChange={e => setRepeat(e.target.checked)} />{tx('Repeat phrase')}</label>
          <label className="flex items-center gap-2 text-sm min-h-11"><input type="checkbox" checked={countIn} disabled={playing} onChange={e => setCountIn(e.target.checked)} />{tx('Count in')}</label>
          <button className="btn-ghost text-xs" disabled={playing} onClick={() => { setRangeStart(1); setRangeEnd(0) }}>{tx('Whole tab')}</button>
        </div>
        <p className="text-xs text-mint">{tx('{bpm} BPM', { bpm: Math.round(tempo * speed) })} · {playing ? tx('Pass {n}', { n: lap || 1 }) : tx('Ready')}{repeat ? ` · ${tx('repeats until stopped')}` : ''}</p>
        {error && <p role="alert" className="text-sm text-[var(--danger)]">{error}</p>}
      </div>
      <div ref={tabScroll} className="overflow-x-auto p-4 font-mono text-sm leading-7 select-none">
        {columns.length === 0 ? (
          <p className="text-[var(--text-muted)] text-sm">{tx('No notes to display.')}</p>
        ) : (
          <div className="inline-block min-w-full">
            <div className="flex items-center whitespace-nowrap text-[10px] text-[var(--text-muted)]" aria-hidden="true"><span className="w-6 shrink-0" /><span> </span>{columns.map((_, i) => <span key={i} className={clsx('inline-block w-8 text-center shrink-0', i >= rangeStart - 1 && i < (rangeEnd || columns.length) && 'text-mint')}>{i + 1}</span>)}</div>
            {Array.from({ length: strings }, (_, s) => (
              <div key={s} className="flex items-center whitespace-nowrap">
                <span className="w-6 text-[var(--text-muted)] text-xs shrink-0">
                  {['e', 'B', 'G', 'D', 'A', 'E'][s] ?? s + 1}
                </span>
                <span className="text-[rgba(93,255,176,0.22)]">|</span>
                {columns.map((col, ci) => {
                  const note = col.find((n) => n.string === s)
                  const active = ci === cursor
                  const conf = note?.confidence
                  const weak = typeof conf === 'number' && conf < 0.4
                  const art =
                    note?.articulation && note.articulation !== 'none'
                      ? note.articulation === 'bend'
                        ? 'b'
                        : note.articulation === 'slide'
                          ? '/'
                          : note.articulation === 'hammer'
                            ? 'h'
                            : note.articulation === 'pull'
                              ? 'p'
                              : ''
                      : ''
                  return (
                    <span
                      key={ci}
                      data-column={s === 0 ? ci : undefined}
                      className={clsx(
                        'inline-block w-8 text-center border-b border-[rgba(93,255,176,0.18)]',
                        active && 'bg-mint/20 text-mint rounded',
                        (ci < rangeStart - 1 || ci > (rangeEnd || columns.length) - 1) && 'opacity-30',
                        weak && !active && 'text-[var(--danger)]/90 opacity-80',
                      )}
                      title={
                        !note
                          ? undefined
                          : typeof conf === 'number' && art
                            ? tx('conf {n} · art {name}', {
                                n: conf.toFixed(2),
                                name: articulationName(note.articulation),
                              })
                            : typeof conf === 'number'
                              ? tx('conf {n}', { n: conf.toFixed(2) })
                              : art
                                ? tx('art {name}', { name: articulationName(note.articulation) })
                                : undefined
                      }
                    >
                      {note ? `${note.fret}${art}` : '—'}
                    </span>
                  )
                })}
                <span className="text-mint/25">|</span>
              </div>
            ))}
          </div>
        )}
      </div>

      <div className="px-4 pb-3 flex flex-wrap gap-3 text-xs text-[var(--text-muted)]">
        {score.tempo ? <span>{tx('♩ = {bpm}', { bpm: score.tempo })}</span> : null}
        {score.timeSig ? (
          <span className="inline-flex items-center gap-1 rounded-md border border-mint/25 bg-mint/10 px-1.5 py-0.5 font-mono text-[11px] text-mint">
            {score.timeSig[0]}/{score.timeSig[1]}
          </span>
        ) : null}
        {score.key ? <span>{tx('· Key hint: {key}', { key: score.key })}</span> : null}
        <span>
          {tx('· {hits} hits · ~{seconds}s', {
            hits: columns.length,
            seconds: Math.max(
              1,
              Math.round(tabPhrase(columns, 0, columns.length - 1).beats * beatDurationSec(tempo, speed)),
            ),
          })}
        </span>
      </div>
    </div>
  )
}
