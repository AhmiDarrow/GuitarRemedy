// Screenshots of the shipped web app, for side-by-side checks against the port.
//
//   node remedyui/tools/capture-web.mjs <base-url> <out-dir> [shot ...]
//
// Needs playwright-core somewhere outside the repo: PW_DIR names the folder whose
// node_modules holds it (`npm i playwright-core` there), and Edge is used through
// channel "msedge". Each shot is a name, a route, a width, a locale and the stores to
// seed into localStorage before the page loads; add your page's shots to SHOTS (or pass
// their names to take only some). Pictures are named `web-<name>.png`, to sit beside the
// port's `gr-<name>.png` from tests/app.rs.

import { createRequire } from 'node:module'
import { mkdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'

const [base, out, ...only] = process.argv.slice(2)
if (!base || !out) {
  console.error('usage: capture-web.mjs <base-url> <out-dir> [shot ...]')
  process.exit(2)
}
const require = createRequire(join(process.env.PW_DIR ?? process.cwd(), 'noop.js'))
const { chromium } = require('playwright-core')

const day = (offset = 0) => {
  const d = new Date()
  d.setDate(d.getDate() + offset)
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
}

/** The stores as the zustand persist middleware writes them. */
const saved = (state) => JSON.stringify({ state, version: 0 })
const app = (locale, extra = {}) => ({
  'guitar-remedy-v1': saved({ onboarded: true, displayName: 'Player', locale, ...extra }),
})
const timer = {
  'guitar-remedy-practice-v1': saved({
    minutes: 20, days: 4, focus: 'balanced', entries: [],
    active: { title: 'Tune up & settle in', seconds: 0, targetMinutes: 2 },
  }),
}

const SHOTS = []
for (const locale of ['en', 'de']) {
  for (const width of [1280, 360]) {
    SHOTS.push({ name: `home-${locale}-${width}`, route: '/', width, store: { ...app(locale), ...timer } })
    SHOTS.push({ name: `profile-${locale}-${width}`, route: '/profile', width, store: { ...app(locale), ...timer } })
  }
}
SHOTS.push({ name: 'onboarding', route: '/', width: 1280, store: { 'guitar-remedy-v1': saved({ locale: 'en' }) } })
SHOTS.push({
  name: 'setup', route: '/', width: 1280, store: { 'guitar-remedy-v1': saved({ locale: 'en' }) },
  act: (p) => p.getByRole('button', { name: 'Get started' }).click(),
})
SHOTS.push({
  name: 'menu-de-360', route: '/', width: 360, store: app('de'),
  act: (p) => p.getByRole('button', { name: 'App-Menü öffnen' }).first().click(),
})
SHOTS.push({
  name: 'journal-en-1280', route: '/profile', width: 1280,
  store: {
    ...app('en', { streak: 1, lastPracticeDate: day() }),
    'guitar-remedy-practice-v1': saved({
      minutes: 20, days: 4, focus: 'balanced', active: null,
      entries: [{ id: 'a', date: day(), title: 'Tune up & settle in', seconds: 95, note: 'Cleaner G string' }],
    }),
  },
})

// Learn and Wiki (`gr-learn-*` in tests/learn_wiki.rs).
const openAll = (p) => p.evaluate(() => document.querySelectorAll('details').forEach((d) => { d.open = true }))
for (const locale of ['en', 'de']) {
  for (const width of [1280, 360]) {
    const store = app(locale, { currentDay: 3 })
    SHOTS.push({ name: `learn-learn-3-${locale}-${width}`, route: '/learn/3', width, store })
    SHOTS.push({ name: `learn-wiki-${locale}-${width}`, route: '/wiki', width, store })
    SHOTS.push({ name: `learn-wiki-article-${locale}-${width}`, route: '/wiki/major-scale', width, store })
    if (locale !== 'en') continue
    SHOTS.push({ name: `learn-learn-3-open-en-${width}`, route: '/learn/3', width, store, act: openAll })
    SHOTS.push({ name: `learn-learn-11-en-${width}`, route: '/learn/11', width, store })
    SHOTS.push({ name: `learn-learn-14-en-${width}`, route: '/learn/14', width, store })
    SHOTS.push({
      name: `learn-learn-9-step3-en-${width}`, route: '/learn/9', width, store,
      act: (p) => p.getByRole('button', { name: 'Go to practice step 3' }).click(),
    })
    SHOTS.push({
      name: `learn-learn-1-saved-en-${width}`, route: '/learn/1', width, store,
      act: async (p) => {
        await p.locator('input[value="ready"]').check()
        await p.getByRole('button', { name: 'Save & complete lesson' }).click()
      },
    })
  }
}

// Practice and Library (tests/practice_library.rs takes the same states): each Practice tool,
// the built-in list, and Your tabs holding one imported riff.
const de = JSON.parse(readFileSync('src/i18n/messages/de.json', 'utf8'))
const say = (locale, english) => (locale === 'de' ? de[english] ?? english : english)
const riffNote = (string, fret, time, confidence) => ({ string, fret, time, duration: 1, confidence })
const riff = {
  id: 'user-test-riff', title: 'Test riff', createdAt: '2026-11-27T10:00:00.000Z',
  updatedAt: '2026-11-27T10:00:00.000Z', sourceKind: 'midi', tempoBpm: 120, tags: ['riff', 'imported', 'user'],
  tab: { title: 'Test riff', tempo: 120, timeSig: [4, 4], measures: [] },
  score: {
    title: 'Test riff', tempo: 120, timeSig: [4, 4],
    notes: [riffNote(5, 0, 0, 0.9), riffNote(5, 3, 1, 0.5), riffNote(4, 2, 2, 0.2), riffNote(3, 0, 3, 0.8)],
  },
}
const tabs = { 'guitarremedy.userTabs.v1': JSON.stringify([riff]) }
for (const locale of ['en', 'de']) {
  for (const width of [1280, 360]) {
    const tool = (name, label) => ({
      name: `practice-${name}-${locale}-${width}`, route: '/practice', width, store: app(locale),
      act: label ? (p) => p.getByRole('button', { name: say(locale, label), exact: true }).first().click() : undefined,
    })
    SHOTS.push(tool('tools'), tool('lab', 'Fretboard lab'), tool('metronome', 'Metronome'), tool('tuner', 'Tuner'))
    SHOTS.push({ name: `practice-library-${locale}-${width}`, route: '/library', width, store: { ...app(locale), ...tabs } })
    SHOTS.push({ name: `practice-mine-${locale}-${width}`, route: '/library?mine=1', width, store: { ...app(locale), ...tabs } })
  }
}
SHOTS.push({
  name: 'practice-editor-en-1280', route: '/library?item=user-test-riff', width: 1280, store: { ...app('en'), ...tabs },
  act: (p) => p.getByRole('button', { name: 'Edit tab' }).click(),
})

// Upload and About: the page, a converted MIDI (`tests/fixtures/upload/riff.mid`) and its
// editor open, beside the port's `gr-upload-*.png`.
const riffMid = join(process.cwd(), 'remedyui', 'tests', 'fixtures', 'upload', 'riff.mid')
const convert = async (p) => {
  await p.setInputFiles('input[type=file]', riffMid)
  await p.getByRole('heading', { name: 'riff' }).waitFor()
}
for (const locale of ['en', 'de']) {
  for (const width of [1280, 360]) {
    SHOTS.push({ name: `upload-page-${locale}-${width}`, route: '/upload', width, store: app(locale) })
    SHOTS.push({ name: `upload-about-${locale}-${width}`, route: '/about', width, store: app(locale) })
    SHOTS.push({ name: `upload-result-${locale}-${width}`, route: '/upload', width, store: app(locale), act: convert })
    SHOTS.push({
      name: `upload-editor-${locale}-${width}`, route: '/upload', width, store: app(locale),
      act: async (p) => {
        await convert(p)
        await p.locator('button:has(svg.lucide-pencil)').first().click()
      },
    })
  }
}


mkdirSync(out, { recursive: true })
const browser = await chromium.launch({ channel: 'msedge', headless: true })
try {
  for (const shot of SHOTS.filter((s) => only.length === 0 || only.includes(s.name))) {
    const context = await browser.newContext({
      viewport: { width: shot.width, height: shot.width < 768 ? 760 : 900 },
      colorScheme: 'dark',
      reducedMotion: 'reduce',
    })
    await context.addInitScript((store) => {
      if (sessionStorage.getItem('seeded')) return
      localStorage.clear()
      for (const [k, v] of Object.entries(store)) localStorage.setItem(k, v)
      sessionStorage.setItem('seeded', '1')
    }, shot.store)
    const page = await context.newPage()
    await page.goto(new URL(shot.route, base).href, { waitUntil: 'networkidle' })
    await page.waitForTimeout(600)
    if (shot.act) {
      await shot.act(page)
      await page.waitForTimeout(400)
    }
    await page.screenshot({ path: join(out, `web-${shot.name}.png`), fullPage: true })
    console.log(`web-${shot.name}.png`)
    await context.close()
  }
} finally {
  await browser.close()
}
