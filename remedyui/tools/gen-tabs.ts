// Parity fixtures for tab_score, tab_edit, user_tabs and tab_phrase:
// `npx vite-node remedyui/tools/gen-tabs.ts`.
import { load, rng, write } from './gen-common'

const S = await load('lib/tabScore.ts')
const E = await load('lib/tabEdit.ts')
const U = await load('lib/userTabs.ts')
const P = await load('lib/tabPhrase.ts')
const { LIBRARY } = await load('data/library.ts')
const R = rng(2)

// Timestamps the shipped code just made become NOW, which the Rust side passes in.
const now = (at: string) => (/^\d{4}-\d\d-\d\dT/.test(at) ? 'NOW' : at)
const stamp = (tab: any) => tab && { ...tab, createdAt: now(tab.createdAt), updatedAt: now(tab.updatedAt) }
const bytes = (buf: ArrayBuffer) => [...new Uint8Array(buf)]
const dropD = [38, 45, 50, 55, 59, 64]

const songs = LIBRARY.filter((i: any) => i.tab).map((i: any, n: number) => ({
  id: i.id,
  tuning: n % 3 === 0 ? dropD : null,
  score: S.tabSongToScore(i.tab, n % 3 === 0 ? { tuning: dropD } : undefined),
}))

const bpm = [-1, 0, 29.4, 29.5, 30, 80.5, 120.4, 299.6, 301, 1e9].map((n) => [
  n,
  S.clampPracticeBpm(n),
  S.clampImportBpm(n),
  S.beatDurationSec(n, 1),
  S.beatsToSeconds(3, n, 0),
  S.beatDurationSec(n, 9),
])

function randomScore(messy: boolean) {
  const notes = []
  let t = 0
  for (let i = R.int(0, 26); i > 0; i--) {
    const note: any = {
      string: R.int(messy ? -2 : 0, messy ? 7 : 5),
      fret: R.int(messy ? -3 : 0, messy ? 30 : 15),
      time: Math.round((t + R.next() * 0.15) * 1000) / 1000,
      duration: R.pick([0.05, 0.1, 0.13, 0.25, 0.5, 1, 1.5]),
    }
    if (R.next() > 0.25) note.midi = R.int(40, 84)
    if (R.next() > 0.4) note.confidence = R.pick([0.1, 0.34, 0.35, 0.5, 0.8, 1.4, -1])
    if (R.next() > 0.85) {
      note.articulation = R.pick(['bend', 'slide', 'hammer', 'pull', 'none'])
      note.bendTarget = R.int(50, 80)
    }
    notes.push(note)
    if (R.next() > 0.3) t += R.pick([0.1, 0.5, 1, 2.5])
  }
  const score: any = { title: R.pick(['Riff', '']), notes }
  if (R.next() > 0.3) score.tempo = R.pick([92.5, 100, 140])
  if (R.next() > 0.5) score.timeSig = R.pick([[3, 4], [4, 4], [6, 8]])
  if (R.next() > 0.7) score.key = 'E minor'
  return score
}

const edits = []
for (let n = 0; n < 40; n++) {
  const tuning = n % 4 === 0 ? dropD : [40, 45, 50, 55, 59, 64]
  E.setEditorTuning(tuning)
  const score = randomScore(n % 2 === 0)
  const index = R.int(0, Math.max(0, score.notes.length - 1))
  const patch = R.pick([
    { fret: 3 }, { string: 4 }, { midi: 71 }, { midi: 30 }, { time: 5 }, { duration: 0.01 },
    { midi: 55, fret: 2 }, { confidence: 2 }, { articulation: 'bend', bendTarget: 66 },
  ])
  const insert = R.pick([undefined, { string: 1, time: 0.5 }, { midi: 60, fret: 8, duration: 2 }])
  const breakdown: any = {
    kind: 'midi', title: 'Import', tempoBpm: 96, keyLabel: 'C major', confidence: 0.5, tab: [], tabNotes: [],
    score: { notes: [] }, warnings: [],
  }
  const applied = E.applyScoreToBreakdown(breakdown, score)
  edits.push({
    tuning,
    score,
    index,
    patch,
    insert: insert ?? {},
    sorted: E.sortScoreNotes(score.notes),
    drop: E.dropLowConfidenceNotes(score),
    strongest: E.keepStrongestBars(score, 2, 4),
    mono: E.lockLeadMono(score),
    refret: E.reFretScore(score, ['auto', 'open', 'mid'][n % 3]),
    tracked: E.updateScoreNoteTracked(score, index, patch),
    deleted: E.deleteScoreNote(score, index),
    inserted: E.insertScoreNote(score, insert),
    tempo: E.setScoreTempo(score, n * 7),
    cleaned: E.cleanUpScore(score),
    converted: E.cleanUpAfterConvert(score),
    custom: E.cleanUpScore(score, { gridDivisions: 16, minConfidence: 0.4, maxNotes: 5, reFret: false }),
    applied: { tab: applied.tab, tabNotes: applied.tabNotes, score: applied.score, tempoBpm: applied.tempoBpm },
  })
}
E.setEditorTuning(null)

const imports = []
for (let n = 0; n < 30; n++) {
  const score = randomScore(false)
  const useEvents = n % 3 === 0
  const b: any = {
    kind: R.pick(['midi', 'musicxml', 'guitarpro', 'audio']),
    title: R.pick(['Test Melody!.mid', 'Ünïcode -- song', '', 'A very long title '.repeat(5)]),
    tempoBpm: R.pick([0, 92.5, 100]),
    keyLabel: R.pick(['C major', '']),
    confidence: 0.7,
    score: useEvents ? { notes: [] } : score,
    tabNotes: useEvents && n % 2 === 0 ? score.notes : [],
    tab: useEvents
      ? score.notes.map((x: any) => ({
          string: 5 - x.string, fret: x.fret, midi: x.midi ?? 0, startBeat: x.time, durationBeats: x.duration,
          noteName: '',
        }))
      : [],
  }
  if (n % 4 === 0) b.timeSig = [3, 4]
  if (n % 5 === 0) b.midiBytes = new Uint8Array(Array.from({ length: n }, (_, i) => (i * 37) % 256)).buffer
  const made = U.breakdownToUserTab(b, { id: 'user-fixed', sourceName: 'in.mid' })
  const out: any = {
    breakdown: { ...b, midiBytes: b.midiBytes ? bytes(b.midiBytes) : null },
    song: U.breakdownToTabSong(b),
    fromScore: U.scoreToTabSong(score),
    userTab: stamp(made),
  }
  if (made) {
    const edited = E.updateScoreNote(made.score, 0, { fret: 3 })
    out.edited = edited
    out.saved = stamp(E.applyScoreToUserTab(made, edited))
    out.ascii = U.userTabToAscii(made)
    out.asciiWide = U.userTabToAscii(made, { colsPerBeat: 4 })
    out.midi = bytes(U.userTabToMidiBytes(made))
    out.midiEmpty = bytes(U.userTabToMidiBytes({ ...made, score: { notes: [] } }))
    out.roundTrip = stamp(U.parseGrTabFile(JSON.stringify(U.userTabToExportPayload(made))))
  }
  imports.push(out)
}

const body = { title: 'Old', tempo: 80, timeSig: [3, 4], measures: [{ notes: [{ string: 0, fret: 3 }] }] }
const files = [
  'nonsense', '7', 'null', '[]', '{}', '{"id":"x"}', '{"tab":{"measures":[]}}', '{"id":"  ","tab":{"measures":[]}}',
  JSON.stringify({ id: 'user-old', tab: body }),
  JSON.stringify({ format: 'guitar-remedy-tab', version: 1, tab: { id: 'h', title: 'Hand made', tab: body } }),
  JSON.stringify({ id: 'a', title: ' ', tempoBpm: -4, tags: ['x', 3, null], tab: { measures: [] } }),
  JSON.stringify({ id: 'b', sourceKind: 'audio', createdAt: 'then', tab: { ...body, title: '' }, score: { notes: 1 } }),
].map((text) => [text, stamp(U.parseImportedTabFile(text))])

const phrases = []
for (let n = 0; n < 40; n++) {
  let t = 0
  const columns = Array.from({ length: R.int(0, 6) }, () => {
    t += R.pick([0.5, 1, 4])
    return Array.from({ length: R.int(1, 3) }, () => ({
      string: 0, fret: 0, time: t, duration: R.pick([0, 0.05, 1, 6]), midi: 60,
    }))
  })
  const start = R.int(-3, 8)
  const end = R.int(-3, 8)
  const out = P.tabPhrase(columns, start, end)
  phrases.push({ columns, start, end, first: out.first, count: out.columns.length, beats: out.beats })
}

write('tabs.json', { songs, bpm, edits, imports, files, phrases })
