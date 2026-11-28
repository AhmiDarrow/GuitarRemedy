// Parity fixtures for midi, musicxml and guitarpro: `npx vite-node remedyui/tools/gen-import.ts`.
import { JSDOM } from 'jsdom'
import { load, rng, write } from './gen-common'

;(globalThis as any).DOMParser = new JSDOM('').window.DOMParser

const M = await load('lib/midi.ts')
const X = await load('lib/musicxml.ts')
const G = await load('lib/guitarpro.ts')
const R = rng(3)

const vlq = (n: number) => {
  const out = [n & 0x7f]
  for (n >>= 7; n > 0; n >>= 7) out.unshift((n & 0x7f) | 0x80)
  return out
}
const be = (n: number, size: number) => Array.from({ length: size }, (_, i) => (n >>> (8 * (size - 1 - i))) & 255)
const chunk = (id: string, data: number[]) => [...id].map((c) => c.charCodeAt(0)).concat(be(data.length, 4), data)

function randomMidi(n: number) {
  const tracks = R.int(1, 3)
  const division = n % 11 === 0 ? 0xe728 : n % 13 === 0 ? 0 : R.pick([96, 480, 960])
  let out = chunk('MThd', [...be(1, 2), ...be(tracks, 2), ...be(division, 2)])
  if (n % 7 === 0) out = out.concat(chunk('junk', [1, 2, 3]))
  for (let t = 0; t < tracks; t++) {
    const data: number[] = []
    let running = 0
    for (let i = R.int(0, 30); i > 0; i--) {
      data.push(...vlq(R.pick([0, 0, 1, 120, 480, 20000])))
      const kind = R.int(0, 9)
      const channel = R.int(0, 2)
      if (kind <= 5) {
        const status = (kind <= 3 ? 0x90 : 0x80) | channel
        if (status !== running) data.push(status)
        running = status
        data.push(R.int(55, 62), R.pick([0, 64, 100]))
      } else if (kind === 6) {
        data.push(0xff, 0x51, 3, ...be(R.pick([500000, 1000000, 428571, 1, 6000000]), 3))
        running = 0xff
      } else if (kind === 7) {
        data.push(0xff, 0x58, 4, R.int(2, 7), R.int(1, 4), 24, 8)
        running = 0xff
      } else if (kind === 8) {
        data.push(0xf0, 3, 1, 2, 0xf7)
        running = 0xf0
      } else {
        const status = R.pick([0xb0, 0xc0, 0xd0, 0xe0, 0xa0]) | channel
        data.push(status, 5)
        if ((status & 0xf0) !== 0xc0 && (status & 0xf0) !== 0xd0) data.push(6)
        running = status
      }
    }
    data.push(0, 0xff, 0x2f, 0)
    out = out.concat(chunk('MTrk', data))
  }
  return out
}

const parseMidi = (data: number[]) => {
  try {
    return M.parseMidi(new Uint8Array(data).buffer)
  } catch {
    return null
  }
}
const midis = Array.from({ length: 120 }, (_, n) => {
  const data = randomMidi(n)
  const parsed = parseMidi(data)
  const at = [0, 1, 479, 480, 5000, 123456]
  return {
    data,
    parsed,
    seconds: parsed && at.map((t) => [t, M.ticksToSeconds(t, parsed.ticksPerQuarter, parsed.tempoMap),
      M.ticksToBeatsWarped(t, parsed.ticksPerQuarter, parsed.tempoMap, 90)]),
  }
})
const badMidi = [[], [1, 2, 3], [...'MThd'].map((c) => c.charCodeAt(0))].map((data) => [data, parseMidi(data)])
const looseMaps = [[], [{ tick: 960, bpm: 90 }, { tick: 480, bpm: 5 }], [{ tick: 0, bpm: 0 }, { tick: 100, bpm: 900 }]]
  .map((map) => [map, [0, 480, 2000].map((t) => M.ticksToSeconds(t, 0, map))])

const built = Array.from({ length: 40 }, () => {
  const notes = Array.from({ length: R.int(0, 8) }, () => ({
    pitch: R.int(-4, 140), start: R.int(0, 4000) / 3, duration: R.int(-5, 900),
    ...(R.next() > 0.5 ? { velocity: R.int(-2, 140) } : {}),
  }))
  const opts: any = { ticksPerQuarter: R.pick([96, 480]) }
  if (R.next() > 0.3) opts.tempoBpm = R.pick([10, 92, 100.5, 500])
  if (R.next() > 0.4) opts.timeSig = R.pick([[3, 4], [7, 8], [2, 2], [5, 16], [4, 1], [0, 0], [99, 6]])
  return { notes, opts, out: [...new Uint8Array(M.buildSimpleMidi(notes, opts))] }
})

const wrap = (inner: string) => `<?xml version="1.0"?><score-partwise><part id="P1">${inner}</part></score-partwise>`
function randomXml() {
  let measures = ''
  for (let m = 1; m <= R.int(1, 3); m++) {
    let notes = ''
    for (let i = R.int(0, 8); i > 0; i--) {
      const chord = R.next() > 0.75 ? '<chord/>' : ''
      const pitch =
        R.next() > 0.85
          ? '<rest/>'
          : `<pitch><step>${R.pick(['C', 'D', 'E', 'F', 'G', 'A', 'B'])}</step>${R.next() > 0.7 ? `<alter>${R.pick([-1, 1])}</alter>` : ''}<octave>${R.int(1, 6)}</octave></pitch>`
      const tech = R.next() > 0.6 ? `<notations><technical><string>${R.int(1, 6)}</string><fret>${R.int(0, 12)}</fret></technical></notations>` : ''
      const lyric = R.next() > 0.85 ? '<lyric><text> la </text></lyric>' : ''
      const voice = R.next() > 0.5 ? `<voice>${R.int(1, 2)}</voice>` : ''
      notes += `<note>${chord}${pitch}<duration>${R.pick([1, 2, 4, 6])}</duration>${voice}${tech}${lyric}</note>`
    }
    const attrs =
      m === 1
        ? `<attributes><divisions>${R.pick([1, 2, 4, 0])}</divisions><key><fifths>${R.int(-7, 7)}</fifths><mode>${R.pick(['major', 'minor'])}</mode></key><time><beats>${R.pick([3, 4, 6, 40])}</beats><beat-type>${R.pick([4, 8, 3])}</beat-type></time></attributes>`
        : ''
    const tempo = R.pick(['', '<sound tempo="132.6"/>', '<direction><metronome><per-minute>88</per-minute></metronome></direction>', '<sound tempo="5000"/>'])
    measures += `<measure${R.next() > 0.2 ? ` number="${m}"` : ''}>${attrs}${tempo}${notes}</measure>`
  }
  const title = R.pick(['<work><work-title>Song &amp; Dance</work-title></work>', '<movement-title>Second</movement-title>', ''])
  return wrap(measures).replace('<part id', `${title}<part id`)
}
const parseXml = (xml: string) => {
  try {
    return X.parseMusicXml(xml)
  } catch {
    return null
  }
}
const demo = {
  title: 'Demo',
  tempoBpm: 132,
  notes: [
    { step: 'E', octave: 4, duration: 1, string: 1, fret: 0 },
    { step: 'F', octave: 4, duration: 2, alter: 1, chord: true, voice: 2 },
  ],
}
const xmls = [
  ...Array.from({ length: 80 }, randomXml),
  '<not-musicxml',
  '',
  '<a></b>',
  `<?xml version="1.0"?><!DOCTYPE score-partwise PUBLIC "-//x//DTD//EN" "http://example.invalid/x.dtd">${wrap('').slice(21)}`,
  X.buildSimpleMusicXml(demo),
].map((xml) => [xml, parseXml(xml)])

const gpNote = () => {
  const kind = R.int(0, 6)
  const dur = R.pick(['', '<duration>1</duration>', '<duration>480</duration>', '<duration>0.5</duration>', '<rhythm figure="3"/>', "<x figure='6'/>", '<duration>99</duration>'])
  if (kind === 0) return `<note><rest/>${dur}</note>`
  if (kind === 1) return `<Note><pitch><step>${R.pick(['c', 'E', 'H'])}</step><octave>${R.int(1, 5)}</octave></pitch>${dur}</Note>`
  if (kind === 2) return `<note><concertPitch><step>F</step><accidental>${R.pick(['Sharp', 'flat', ''])}</accidental><octave>3</octave></concertPitch>${dur}</note>`
  if (kind === 3) return `<note><property name="midi"><value>${R.pick([8, 64, 200])}</value></property>${dur}</note>`
  if (kind === 4) return `<note id="1"/><note>${dur}</note>`
  return `<note><string>${R.int(0, 8)}</string><fret>${R.int(-2, 20)}</fret>${dur}</note>`
}
const gpifs = [
  ...Array.from({ length: 40 }, () => {
    const head = R.pick(['<title>Waltz</title>', '<WorkName>Work</WorkName>', '<Score title="Attr">', '<title/>', ''])
    const tempo = R.pick(['', '<tempo>90</tempo>', '<tempo>999</tempo>'])
    const time = R.pick(['', '<time>3/4</time>', '<TimeSignature>6 / 8</TimeSignature>', '<numerator>5</numerator><denominator>4</denominator>', '<time>x</time>'])
    return `<?xml version="1.0"?><GPIF>${head}${tempo}${time}${Array.from({ length: R.int(0, 8) }, gpNote).join('')}</GPIF>`
  }),
]
const tunings = [null, [38, 45, 50, 55, 59, 64]]
const gpif = gpifs.map((xml, i) => {
  const tuning = tunings[i % 2]
  G.setGuitarProOpenTuning(tuning)
  return { xml, tuning, out: G.parseGpif(xml) }
})
G.setGuitarProOpenTuning(null)

const text = (s: string) => [...new TextEncoder().encode(s)]
const header = (s: string) => text(s).concat(new Array(40).fill(0))
const gpFiles: Array<[number[], string]> = [
  [[], 'empty.gp'],
  [header('FICHIER GUITAR PRO v5.00'), 'demo.gp5'],
  [[0, 24, ...text('FICHIER GUITARE PRO v3.0'), ...new Array(80).fill(7)], 'old.gp3'],
  [new Array(64).fill(1), 'noise.gp4'],
  [new Array(64).fill(1), 'noise.bin'],
  [text(gpifs[0]), 'a.gpif'],
  [text(gpifs[1]), 'renamed.dat'],
  [text(X.buildSimpleMusicXml(demo)), 'm.xml'],
  [text('PK\x03\x04 truncated'), 'broken.gpx'],
  [text('plain words'), 'song.one.GP'],
]
const gp = []
for (const [data, name] of gpFiles) {
  gp.push({ data, name, out: await G.parseGuitarPro(new Uint8Array(data).buffer, name) })
}
const gpNames = ['a.gp', 'a.GP5', 'a.gpx', 'a.gp7', 'a.gpif', 'a.gp6', 'gp', 'a.mid', ''].map((n) => [n, G.isGuitarProName(n)])

write('import.json', { midis, badMidi, looseMaps, built, xmls, demoXml: X.buildSimpleMusicXml(demo), gpif, gp, gpNames })
