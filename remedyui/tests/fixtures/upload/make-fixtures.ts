// Upload fixtures written by the shipped 0.3.x code (Windows, Node with vite-node and jsdom):
//   GR_SRC=<web>/src npx vite-node make-fixtures.ts <out>
//   zip.ps1 riff.mxl META-INF/container.xml=mxl/META-INF/container.xml score.musicxml=mxl/score.musicxml
//   zip.ps1 riff.gp Content/score.gpif=gp/Content/score.gpif
//   tomp3.ps1 -In public/samples/twinkle_melody.wav -Out twinkle_melody.mp3   (Windows' own encoder)
// Invented music only ("Test riff": A minor pentatonic).
import { mkdirSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { JSDOM } from 'jsdom'
;(globalThis as any).DOMParser = new JSDOM('').window.DOMParser

const src = resolve(process.env.GR_SRC!)
const load = (p: string): Promise<any> => import(/* @vite-ignore */ join(src, p))
const out = resolve(process.argv[2])
mkdirSync(out, { recursive: true })

const M = await load('lib/midi.ts')
const X = await load('lib/musicxml.ts')
const B = await load('lib/breakdown.ts')
const U = await load('lib/userTabs.ts')

// A, C, D, E, G, A, G, E (quarter notes) at 96 BPM.
const pitches = [57, 60, 62, 64, 67, 69, 67, 64]
const midi = new Uint8Array(
  M.buildSimpleMidi(
    pitches.map((p, i) => ({ pitch: p, start: i * 480, duration: 480, velocity: 90 })),
    { ticksPerQuarter: 480, tempoBpm: 96, timeSig: [4, 4] },
  ),
)
writeFileSync(join(out, 'riff.mid'), midi)

const steps: Array<[string, number, number, number]> = [
  // step, octave, string (1 = high e), fret
  ['A', 3, 6, 5], ['C', 4, 6, 8], ['D', 4, 5, 5], ['E', 4, 5, 7],
  ['G', 4, 4, 5], ['A', 4, 4, 7], ['G', 4, 4, 5], ['E', 4, 5, 7],
]
const xml = X.buildSimpleMusicXml({
  title: 'Test riff (MusicXML)',
  notes: steps.map(([step, octave, string, fret]) => ({ step, octave, duration: 1, string, fret })),
  divisions: 1,
  tempoBpm: 96,
})
writeFileSync(join(out, 'riff.musicxml'), xml)
// The compressed score's contents (zipped by the caller).
mkdirSync(join(out, 'mxl', 'META-INF'), { recursive: true })
writeFileSync(
  join(out, 'mxl', 'META-INF', 'container.xml'),
  '<?xml version="1.0" encoding="UTF-8"?><container><rootfiles><rootfile full-path="score.musicxml"/></rootfiles></container>',
)
writeFileSync(join(out, 'mxl', 'score.musicxml'), xml.replace('Test riff (MusicXML)', 'Test riff (MXL)'))

// A Guitar Pro 7 package's score (zipped by the caller as Content/score.gpif).
const gpif =
  '<?xml version="1.0"?><GPIF><Score><Title>Test riff (GP)</Title></Score><tempo>96</tempo>' +
  steps.map(([, , string, fret]) => `<note><string>${string}</string><fret>${fret}</fret><duration>480</duration></note>`).join('') +
  '</GPIF>'
mkdirSync(join(out, 'gp', 'Content'), { recursive: true })
writeFileSync(join(out, 'gp', 'Content', 'score.gpif'), gpif)
writeFileSync(join(out, 'riff.gpif'), gpif)
// Classic Guitar Pro binary the parser cannot read: a placeholder that never saves.
writeFileSync(join(out, 'classic.gp5'), new Uint8Array([0x18, ...new TextEncoder().encode('FICHIER GUITAR PRO v5.00'), 0, 0, 0, 1, 2, 3]))

// What 0.3.x exported from Your tabs for the MIDI above.
const b = B.midiBytesToGuitarTabs(midi.buffer, 'riff.mid', { statusMessage: 'MIDI → tabs · ready' })
const tab = U.breakdownToUserTab(b, { sourceName: 'riff.mid' })
tab.title = 'Test riff (grtab)'
writeFileSync(join(out, 'riff.grtab.json'), JSON.stringify(U.userTabToExportPayload(tab), null, 2))
console.log('notes', b.tabNotes.length, 'key', b.keyLabel, 'tab', tab.id)
