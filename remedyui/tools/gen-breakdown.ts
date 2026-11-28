// Parity fixtures for breakdown.ts (song import analysis): `npx vite-node remedyui/tools/gen-breakdown.ts`.
// Every case sets the session tuning, the editor tuning (tabEdit) and the position preference
// together, as the upload page does; the Rust port takes them as one ImportSettings.
import { JSDOM } from 'jsdom'
import { load, rng, write } from './gen-common'

;(globalThis as any).DOMParser = new JSDOM('').window.DOMParser
// Node has no Web Audio: a decoder that refuses, like a browser given a file it cannot read.
;(globalThis as any).AudioContext = class {
  decodeAudioData() {
    return Promise.reject(new Error('Unable to decode audio data'))
  }
  close() {
    return Promise.resolve()
  }
}

const B = await load('lib/breakdown.ts')
const M = await load('lib/midi.ts')
const X = await load('lib/musicxml.ts')
const E = await load('lib/tabEdit.ts')
const R = rng(11)

const TUNINGS = [
  [40, 45, 50, 55, 59, 64],
  [38, 45, 50, 55, 59, 64],
  [36, 43, 48, 53, 57, 62],
  [38, 45, 50, 55, 57, 62],
]
const PREFERS = ['auto', 'open', 'mid']
const settings = () => ({ tuning: R.pick(TUNINGS), prefer: R.pick(PREFERS) })
function use(s: { tuning: number[]; prefer: string }) {
  B.setSessionTuning(s.tuning)
  E.setEditorTuning(s.tuning)
  B.setSessionPreferPosition(s.prefer)
}
const bytes = (buf: ArrayBuffer | undefined) => (buf ? [...new Uint8Array(buf)] : null)
const view = (b: any) => ({ ...b, midiBytes: bytes(b.midiBytes), isPlaceholder: !!b.isPlaceholder })
const attempt = <T>(f: () => T) => {
  try {
    return { ok: f() }
  } catch (e) {
    return { err: (e as Error).message }
  }
}

const melody = (n: number, lo = 36, hi = 88) => Array.from({ length: n }, () => R.int(lo, hi))

// --- analyzeNotes / estimateNoteConfidence ---
const analyze = Array.from({ length: 40 }, (_, n) => {
  const s = settings()
  use(s)
  const midis = n === 0 ? [] : n === 1 ? [-5, 140, 60] : melody(R.int(1, 14))
  const title = R.pick([undefined, 'Riff', ''])
  const opts: any = {}
  if (R.next() > 0.5) opts.tempoBpm = R.pick([0, -3, 90, 1000, 72.6])
  if (R.next() > 0.5) opts.timeSig = R.pick([[3, 4], [0, 0], [7.6, 8], [40, -2], [6, 8]])
  return { s, midis, title, opts, out: view(B.analyzeNotes(midis, title, opts)) }
})
const confidence = Array.from({ length: 60 }, (_, n) => {
  const midis = n === 0 ? [] : melody(R.int(1, 60), R.pick([0, 30, 50]), R.pick([55, 70, 127]))
  const opts: any = {}
  if (R.next() > 0.4) opts.avgFrameConf = R.pick([0, 0.2, 0.55, 0.9, 1.7, -1])
  if (R.next() > 0.3) opts.source = R.pick(['midi', 'audio', 'musicxml', 'gp'])
  return { midis, opts, out: B.estimateNoteConfidence(midis, opts) }
})

// --- midiToBreakdown on parse results (tempo maps, meters, SMPTE) ---
const parsedCases = Array.from({ length: 40 }, (_, n) => {
  const s = settings()
  use(s)
  const tpq = R.pick([0, 96, 480, 960])
  let tick = 0
  const notes = Array.from({ length: R.int(0, 12) }, () => {
    if (R.next() > 0.3) tick += R.pick([0, 120, 240, 480, 960])
    return {
      pitch: R.int(30, 90), startTick: tick, durationTicks: R.pick([0, 1, 60, 240, 480, 1500]),
      velocity: 80, channel: 0, track: 0,
    }
  })
  const tempoMap = R.next() > 0.5 ? [{ tick: 0, bpm: R.pick([60, 100, 133.3]) }, { tick: R.pick([240, 480, 2000]), bpm: R.pick([60, 140, 90]) }] : [{ tick: 0, bpm: R.pick([0, 88, 120, 500]) }]
  const parsed = {
    format: 0, ticksPerQuarter: tpq, trackCount: 1, notes,
    tempoBpm: tempoMap[0].bpm, tempoMap, hasTempoChanges: tempoMap.length > 1,
    timeSignature: R.pick([{ numerator: 4, denominator: 4 }, { numerator: 3, denominator: 4 }, { numerator: 0, denominator: 0 }, { numerator: 20, denominator: 8 }]),
    pitchClasses: [], smpteDivision: n % 9 === 0,
  }
  const cleanUp = R.next() > 0.6
  const title = R.pick(['Song', ''])
  return { s, parsed, title, cleanUp, out: view(B.midiToBreakdown(parsed, title, { cleanUp })) }
})

// --- midiBytesToGuitarTabs ---
const vlq = (n: number) => {
  const out = [n & 0x7f]
  for (n >>= 7; n > 0; n >>= 7) out.unshift((n & 0x7f) | 0x80)
  return out
}
const be = (n: number, size: number) => Array.from({ length: size }, (_, i) => (n >>> (8 * (size - 1 - i))) & 255)
const chunk = (id: string, data: number[]) => [...id].map((c) => c.charCodeAt(0)).concat(be(data.length, 4), data)
function chordMidi() {
  const data: number[] = [0, 0xff, 0x51, 3, ...be(R.pick([500000, 400000]), 3)]
  for (let i = R.int(1, 6); i > 0; i--) {
    const pitches = melody(R.int(1, 3), 40, 76)
    for (const p of pitches) data.push(0, 0x90, p, 90)
    data.push(...vlq(R.pick([240, 480])), 0x80, pitches[0], 0)
    for (const p of pitches.slice(1)) data.push(0, 0x80, p, 0)
  }
  data.push(0, 0xff, 0x2f, 0)
  return chunk('MThd', [...be(0, 2), ...be(1, 2), ...be(480, 2)]).concat(chunk('MTrk', data))
}
const MSGS = ['Unknown format', 'Done', 'MIDI → tabs · ready']
const midiFiles = Array.from({ length: 36 }, (_, n) => {
  const s = settings()
  use(s)
  let data: number[]
  if (n === 0) data = []
  else if (n === 1) data = [1, 2, 3, 4]
  else if (n % 3 === 0) data = chordMidi()
  else {
    let at = 0
    const notes = melody(R.int(0, 10), 30, 90).map((pitch) => ({ pitch, start: (at += R.pick([0, 240, 480])), duration: R.pick([120, 480, 960]) }))
    data = [...new Uint8Array(M.buildSimpleMidi(notes, { tempoBpm: R.pick([undefined, 88, 140]), timeSig: R.pick([undefined, [3, 4], [6, 8]]) }))]
  }
  const name = R.pick(['take.mid', 'a.b.midi', '.mid', 'song'])
  const extra: any = {}
  if (R.next() > 0.5) extra.kind = R.pick(['audio', 'midi', 'unknown'])
  if (R.next() > 0.5) extra.warnings = [R.pick(MSGS)]
  if (R.next() > 0.6) extra.statusMessage = R.pick(MSGS)
  if (R.next() > 0.6) extra.confidence = R.pick([0, 0.4, 0.99])
  if (R.next() > 0.5) extra.cleanUp = true
  const out = attempt(() => view(B.midiBytesToGuitarTabs(new Uint8Array(data).buffer, name, extra)))
  return { s, data, name, extra, out }
})

// --- audioMidiToBreakdown on converter results ---
const ARTS = ['none', 'bend', 'slide', 'hammer', 'pull']
const WARN = ['Estimated tempo ≈ 120 BPM from onset energy.', 'Audio → MIDI done']
const audio = Array.from({ length: 30 }, (_, n) => {
  const s = settings()
  use(s)
  const tempoBpm = R.pick([0, 72, 100, 141])
  let t = 0
  const notes = Array.from({ length: n === 0 ? 0 : R.int(1, 24) }, () => {
    t += R.pick([0, 0.08, 0.25, 0.5])
    const durationSec = R.pick([0.05, 0.2, 0.6])
    const note: any = {
      pitch: R.int(38, 86), start: Math.round((t / 0.5) * 480), duration: Math.max(1, Math.round((durationSec / 0.5) * 480)),
      velocity: R.int(20, 127), timeSec: t, durationSec,
    }
    if (R.next() > 0.4) note.confidence = R.int(0, 100) / 100
    if (R.next() > 0.6) note.articulation = R.pick(ARTS)
    if (R.next() > 0.7) note.bendTarget = note.pitch + R.int(-2, 2)
    return note
  })
  const midiTempo = tempoBpm || 120
  const midiBytes = M.buildSimpleMidi(
    notes.map((x) => ({ pitch: x.pitch, start: x.start, duration: Math.max(1, x.duration), velocity: x.velocity })),
    { ticksPerQuarter: 480, tempoBpm: midiTempo, timeSig: [4, 4] },
  )
  const durationSec = R.pick([3, 12.34, 61])
  const converted = {
    notes, midiBytes, tempoBpm: midiTempo, detectedTempoBpm: R.pick([midiTempo, 97.5]), durationSec,
    sampleRate: R.pick([44100, 48000]), warnings: R.next() > 0.5 ? [R.pick(WARN)] : [],
    analyzedSec: R.pick([0, durationSec, Math.min(durationSec, 2.5)]), trimSec: 0,
  }
  const name = R.pick(['clip.mp3', 'take.v2.wav', '.mp3', 'raw'])
  return { s, converted: { ...converted, midiBytes: bytes(midiBytes) }, name, out: view(B.audioMidiToBreakdown(converted, name)) }
})

// --- breakdownFile: every route, with its progress messages ---
const wrap = (inner: string) => `<?xml version="1.0"?><score-partwise><part id="P1">${inner}</part></score-partwise>`
function randomXml() {
  let measures = ''
  for (let m = 1; m <= R.int(1, 3); m++) {
    let notes = ''
    for (let i = R.int(0, 8); i > 0; i--) {
      const chord = R.next() > 0.75 ? '<chord/>' : ''
      const pitch = R.next() > 0.85 ? '<rest/>' : `<pitch><step>${R.pick(['C', 'D', 'E', 'F', 'G', 'A', 'B'])}</step>${R.next() > 0.7 ? `<alter>${R.pick([-1, 1])}</alter>` : ''}<octave>${R.int(1, 6)}</octave></pitch>`
      const tech = R.next() > 0.6 ? `<notations><technical><string>${R.int(0, 7)}</string><fret>${R.int(0, 12)}</fret></technical></notations>` : ''
      const voice = R.next() > 0.5 ? `<voice>${R.int(1, 2)}</voice>` : ''
      notes += `<note>${chord}${pitch}<duration>${R.pick([1, 2, 4, 6])}</duration>${voice}${tech}</note>`
    }
    const attrs = m === 1
      ? `<attributes><divisions>${R.pick([1, 2, 4, 0])}</divisions><key><fifths>${R.int(-9, 9)}</fifths><mode>${R.pick(['major', 'minor', 'Minor', ''])}</mode></key><time><beats>${R.pick([3, 4, 6, 40])}</beats><beat-type>${R.pick([4, 8])}</beat-type></time></attributes>`
      : ''
    const tempo = R.pick(['', '<sound tempo="132.6"/>', '<sound tempo="5000"/>'])
    measures += `<measure number="${m}">${attrs}${tempo}${notes}</measure>`
  }
  const title = R.pick(['<work><work-title>Song &amp; Dance</work-title></work>', ''])
  return wrap(measures).replace('<part id', `${title}<part id`)
}
const gpNote = () => {
  const kind = R.int(0, 3)
  const dur = R.pick(['', '<duration>1</duration>', '<duration>480</duration>', '<rhythm figure="3"/>'])
  if (kind === 0) return `<note><rest/>${dur}</note>`
  if (kind === 1) return `<Note><pitch><step>${R.pick(['c', 'E', 'G'])}</step><octave>${R.int(2, 5)}</octave></pitch>${dur}</Note>`
  if (kind === 2) return `<note><property name="midi"><value>${R.pick([45, 64, 71])}</value></property>${dur}</note>`
  return `<note><string>${R.int(0, 7)}</string><fret>${R.int(-2, 20)}</fret>${dur}</note>`
}
const gpif = () => {
  const head = R.pick(['<title>Waltz</title>', ''])
  const time = R.pick(['', '<time>3/4</time>'])
  return `<?xml version="1.0"?><GPIF>${head}<tempo>${R.pick([90, 999])}</tempo>${time}${Array.from({ length: R.int(0, 8) }, gpNote).join('')}</GPIF>`
}
const text = (s: string) => [...new TextEncoder().encode(s)]
const header = (s: string) => text(s).concat(new Array(40).fill(0))
const files: Array<[number[], string, string | undefined]> = [
  [chordMidi(), 'song.mid', undefined],
  [[1, 2, 3], 'broken.MIDI', undefined],
  ...Array.from({ length: 24 }, () => [text(randomXml()), R.pick(['a.xml', 'b.MusicXML']), undefined] as [number[], string, undefined]),
  [[0xef, 0xbb, 0xbf, ...text(randomXml())], 'bom.xml', undefined],
  [text('<a></b>'), 'bad.xml', undefined],
  [[], 'empty.gp', undefined],
  [header('FICHIER GUITAR PRO v5.00'), 'demo.gp5', undefined],
  [new Array(64).fill(1), 'noise.gp4', undefined],
  ...Array.from({ length: 10 }, () => [text(gpif()), R.pick(['a.gpif', 'b.gp'])] as [number[], string]).map(([d, n]) => [d, n, undefined] as [number[], string, undefined]),
  [text(X.buildSimpleMusicXml({ title: 'Demo', tempoBpm: 132, notes: [{ step: 'E', octave: 4, duration: 1, string: 1, fret: 0 }, { step: 'G', octave: 4, duration: 2 }] })), 'pack.gpif', undefined],
  [[1, 2, 3, 4], 'song.mp3', undefined],
  [[9, 9], 'x.bin', 'audio/mpeg'],
  [[9, 9], 'clip.CAF', 'text/plain'],
  [[], '', 'video/webm; codecs=opus'],
  [chordMidi(), 'notes.txt', 'text/plain'],
  [text('hello'), 'notes.txt', undefined],
]
const fileCases = []
for (const [data, name, type] of files) {
  const s = settings()
  use(s)
  const progress: Array<[string, string]> = []
  const file: any = { name, arrayBuffer: async () => new Uint8Array(data).buffer }
  if (type !== undefined) file.type = type
  let out: any
  try {
    out = { ok: view(await B.breakdownFile(file, { onProgress: (stage: string, msg: string) => progress.push([stage, msg]) })) }
  } catch (e) {
    out = { err: (e as Error).message }
  }
  fileCases.push({ s, data, name, type: type ?? null, progress, out })
}

// --- small helpers ---
use({ tuning: TUNINGS[0], prefer: 'auto' })
const stubs = ['x.gp5', '', '.gp', 'Song Name.gp4'].map((name) => ({ name, out: view(B.breakdownGuitarProStub(name)) }))
const ascii = Array.from({ length: 30 }, () => {
  const tab = Array.from({ length: R.int(0, 12) }, () => ({
    string: R.int(-1, 7), fret: R.int(-3, 30), midi: 60, startBeat: R.pick([0, 0.5, 1.25, 3.9, 7, 12, 17.5, -1]), durationBeats: 1, noteName: '',
  }))
  const measures = R.pick([0, 1, 2, 4])
  const opts: any = {}
  if (R.next() > 0.5) opts.beatsPerMeasure = R.pick([0, 3, 4, 20])
  if (R.next() > 0.5) opts.colsPerBeat = R.pick([0, 1, 2, 9])
  return { tab, measures, opts, out: B.tabToAscii(tab, measures, opts) }
})
const uploads = [
  'song.mp3', 'clip.CAF', 'a.Wave', 'x.mp3.txt', 'tab.mid', 'noext', '.ogg', 'a.weba', 'x.opus',
].map((name) => [name, B.isAudioUploadName(name)])
const mimes = [
  'audio/mpeg', 'AUDIO/X-M4A', ' audio/ogg ', 'audio/ogg;codecs=opus', 'audio/ogg ; x', 'audio/ogg x', 'audio/ogg;\nx',
  'video/webm', 'video/ogg', 'audio/x-ms-wma', 'audio/mpeg3', 'audio', 'text/plain', '',
].map((m) => [m, B.isAudioUploadMime(m)])
const strings = Array.from({ length: 12 }, (_, i) => i - 3).map((s) => ({
  s,
  toDisplay: B.theoryStringToDisplay(s),
  toTheory: B.displayStringToTheory(s),
  xmlTheory: B.musicXmlStringToTheory(s),
  xmlDisplay: B.musicXmlStringToDisplay(s),
}))
const asserts = [-1, 0, 2.4, 2.5, 5, 5.6, 6].map((s) => ({
  s, theory: attempt(() => B.assertTheoryString(s)), display: attempt(() => B.assertDisplayString(s, 'row')),
}))
const explained = B.remedyExplanation(B.analyzeNotes([60, 64, 67], 'Triad'))

write('breakdown.json', {
  analyze, confidence, parsedCases, midiFiles, audio, fileCases, stubs, ascii, uploads, mimes, strings, asserts, explained,
  uploadAccept: B.UPLOAD_ACCEPT, audioExtensions: B.AUDIO_EXTENSIONS, audioFormats: B.AUDIO_FORMATS_LABEL,
})
