// Parity fixtures for wiki_markdown, practice_plan, metronome and the stores:
// `npx vite-node remedyui/tools/gen-app.ts`.
import { load, rng, write } from './gen-common'

const memory = new Map<string, string>()
// Node has its own `localStorage` accessor, so a plain assignment would not replace it.
const fake = {
  getItem: (k: string) => memory.get(k) ?? null,
  setItem: (k: string, v: string) => void memory.set(k, v),
  removeItem: (k: string) => void memory.delete(k),
}
Object.defineProperty(globalThis, 'localStorage', { value: fake, configurable: true })
// zustand's persist reaches it through `window`.
;(globalThis as any).window = { localStorage: fake }

const W = await load('lib/wikiMarkdown.ts')
const P = await load('lib/practicePlan.ts')
const M = await load('lib/metronome.ts')
const A = await load('store/appStore.ts')
const L = await load('store/lessonStore.ts')
const C = await load('store/practiceStore.ts')
const { WIKI_ARTICLES } = await load('data/wiki.ts')
const R = rng(4)

const pieces = [
  '## Title', '### Sub: it!', '##  Title ', '#### four', '##no', '# one', '', '   ', 'plain words', '  indented words ',
  '- item', '  -  spaced', '-no', '1. first', '  22.  second', '3.no', '| a | b |', '|---|:-:|', '| |  |', '|only', '---|---',
  '```', ' ```js', 'e |--0--', '## ¿Qué? -- Ünïcode_ok', '## !!!', '##\tTab', `## ${'long '.repeat(30)}`,
]
const bodies = [
  ...WIKI_ARTICLES.map((a: any) => a.body),
  ...Array.from({ length: 150 }, () => Array.from({ length: R.int(0, 14) }, () => R.pick(pieces)).join(R.pick(['\n', '\r\n']))),
]
const wiki = bodies.map((body, i) => ({
  // The shipped articles are read from the built-in data on the Rust side.
  body: i < WIKI_ARTICLES.length ? null : body,
  article: i < WIKI_ARTICLES.length ? WIKI_ARTICLES[i].id : null,
  nodes: W.parseWikiBody(body),
  headings: W.sectionHeadingsFromBody(body),
  plain: i < WIKI_ARTICLES.length ? null : W.wikiBodyPlainText(body),
}))

const plans = []
for (let n = 0; n < 160; n++) {
  const day = R.pick([0, 1, 366, R.int(1, 365), R.int(1, 365), R.int(1, 365)])
  const minutes = R.pick([5, 10, 20, 25, 30])
  const focus = R.pick(['balanced', 'chords', 'rhythm', 'lead'])
  const sessions: any = {}
  for (let i = R.int(0, 3); i > 0; i--) {
    sessions[R.pick([0, 2, 3, 40, 200, 400])] = {
      segment: 0, checked: {}, note: '', reviewDue: R.pick(['2026-09-24', '2026-09-26', '2026-09-27', '2026-10-30']),
    }
  }
  const favorites = n % 3 === 0 ? ['blues', 'pent', R.pick(['x', 'ode-to-joy'])] : []
  plans.push({ day, minutes, focus, sessions, favorites, out: P.practicePlan(day, minutes, focus, sessions, favorites, '2026-09-27') })
}

const metronome = {
  clicks: Array.from({ length: 200 }, () => {
    const click = R.int(0, 200)
    const cfg = { beatsPerBar: R.int(2, 7), subdivision: R.int(1, 4), accent: R.next() > 0.5 }
    const countingIn = R.next() > 0.7
    return {
      click, ...cfg, countingIn,
      barBeat: M.beatInBar(click, cfg.beatsPerBar, cfg.subdivision),
      down: M.isDownbeat(click, cfg.beatsPerBar, cfg.subdivision),
      kind: M.clickKind(click, cfg, { countingIn }),
      countIn: M.countInClickCount(click % 5, cfg.beatsPerBar, cfg.subdivision),
      step: M.subBeatDurationSec(click * 3, cfg.subdivision),
    }
  }),
  taps: Array.from({ length: 80 }, () => {
    let t = 1000
    const taps = Array.from({ length: R.int(0, 7) }, () => (t += R.pick([50, 100, 101, 300, 500, 505, 900, 2499, 2500, 9000])))
    return [taps, M.bpmFromTaps(taps)]
  }),
}

const app = () => A.useAppStore.getState()
const saved = (key: string) => memory.get(key)!
const appSteps: any[] = []
const step = (op: string, ...args: any[]) => {
  ;(app() as any)[op](...args)
  appSteps.push({ op, args, state: JSON.parse(saved('guitar-remedy-v1')).state, tuning: app().getTuning(), metronomeOn: app().metronomeOn })
}
step('setDisplayName', '')
step('setLefty', true)
step('setHandedness', 'right')
step('setTuningName', 'drop_d')
step('setCustomTuning', [38, 45.5, 50, 200, -4, 64])
step('setCustomTuning', [1, 2, 3])
step('setTuningName', 'bogus')
step('setA4', 432.4)
step('setA4', 500)
step('setBpm', 999)
step('setBpm', 91.5)
step('setTimeSignatureBeats', 0)
step('setTimeSignatureBeats', 11)
step('setMetronomeSubdivision', 3)
step('setMetronomeSubdivision', 7)
step('setMetronomeCountInBars', 9)
step('setMetronomeAccent', false)
step('setMetronomeOn', true)
step('resetMetronomeDefaults')
step('completeOnboarding', '  Ahmi ', true)
step('completeOnboarding', ' ')
step('toggleFavorite', 'a')
step('toggleFavorite', 'b')
step('toggleFavorite', 'a')
step('completeLesson', 5)
step('completeLesson', 2)
step('completeLesson', 5)
step('completeLesson', 365)
step('setCurrentDay', 0)
step('setLocale', 'de')
step('setLocale', 'xx')
step('setNoteSpelling', 'german')

const merges = []
for (const stored of [
  { onboardingDone: true, displayName: '  ', locale: 'zz', noteSpelling: 'nope' },
  { displayName: ' Test User ', bpm: 120, favorites: ['x'], locale: 'fr', lastPracticeDate: '2026-01-01', streak: 3 },
  {},
]) {
  A.useAppStore.setState(A.useAppStore.getInitialState(), true)
  const text = JSON.stringify({ state: stored, version: 0 })
  memory.set('guitar-remedy-v1', text)
  await A.useAppStore.persist.rehydrate()
  app().setShowDegrees(app().showDegrees)
  merges.push({ text, state: JSON.parse(saved('guitar-remedy-v1')).state })
}

const reviews = ['2026-09-30', '2026-12-31', '2028-02-27', '2026-02-28', '2000-02-28', '2100-02-28'].map((d) => {
  const [y, m, day] = d.split('-').map(Number)
  const now = new Date(y, m - 1, day, 23, 30)
  return [d, ['building', 'steady', 'ready'].map((c) => L.nextReview(c, now)),
    C.practiceWeek([{ id: '1', date: d, title: '', seconds: 90, note: '' }], now, 'en-US')]
})
const lessons = L.useLessonStore.getState()
lessons.update(3, { segment: 2, checked: { 'teach-0': true }, note: 'Clear Em' })
lessons.update(3, { practiceStep: 1 })
lessons.update(4, { note: 'Slow G changes' })
const lessonSaved = saved('guitar-remedy-lessons-v1')

write('app.json', { wiki, plans, metronome, appSteps, merges, reviews, lessonSaved })
