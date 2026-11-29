// The page headless Edge ran at http://tauri.localhost/#1, then again at #2, with a new
// --user-data-dir (see make-fixture.ps1); leveldb/ is that profile's "Local Storage/leveldb".
// Invented data only. The stores are written as GuitarRemedy 0.3.x's zustand persist wrote them.
const saved = (state) => JSON.stringify({ state, version: 0 })
const tab = {
  id: 'user-test-riff-1', title: 'Test riff ひばり 🎸', createdAt: '2026-01-02T03:04:05.000Z',
  updatedAt: '2026-01-02T03:04:05.000Z', sourceKind: 'midi', sourceName: 'riff.mid',
  keyLabel: 'A Minor Pentatonic', tempoBpm: 96, confidence: 0.9,
  tab: { title: 'Test riff', tempo: 96, timeSig: [4, 4], measures: [{ notes: [
    { string: 5, fret: 5, start: 0 }, { string: 5, fret: 8, start: 1 },
    { string: 4, fret: 5, start: 2 }, { string: 4, fret: 7, start: 3 },
  ] }] },
  score: { title: 'Test riff', tempo: 96, timeSig: [4, 4], strings: 6, notes: [
    { string: 5, fret: 5, time: 0, duration: 1, midi: 45 }, { string: 5, fret: 8, time: 1, duration: 1, midi: 48 },
    { string: 4, fret: 5, time: 2, duration: 1, midi: 50 }, { string: 4, fret: 7, time: 3, duration: 1, midi: 52 },
  ] },
  tags: ['user', 'converted', 'midi'],
}
if (location.hash === '#1') {
  localStorage.setItem('guitar-remedy-v1', saved({
    displayName: 'Old Name', onboarded: true, streak: 2, locale: 'en', completedLessons: [1],
  }))
  localStorage.setItem('guitar-remedy-lessons-v1', saved({ sessions: {
    3: { segment: 2, checked: { a: true }, note: 'Müde Finger', confidence: 'steady',
      reviewedAt: '2026-01-02', reviewDue: '2026-01-05' },
  } }))
  // Latin-1 storage with a byte above ASCII.
  localStorage.setItem('guitar-remedy-practice-v1', saved({
    minutes: 30, days: 5, focus: 'lead', active: null,
    entries: [{ id: 'e1', date: '2026-01-02', title: 'Café warm-up', seconds: 300, note: 'Ünïcode note' }],
  }))
  // Stored as UTF-16; the second entry is not a tab.
  localStorage.setItem('guitarremedy.userTabs.v1', JSON.stringify([tab, { broken: true }]))
  // An out-of-range A4 and a bad gate; the rest reads.
  localStorage.setItem('guitar-remedy-tuner-v1', saved({
    a4: 999, tuningName: 'drop_d', customTuning: [40, 45, 50, 55, 59, 64], steelStrings: false, rmsGate: 'loud',
  }))
} else {
  // Written in a second run: it must win over the first run's value.
  localStorage.setItem('guitar-remedy-v1', saved({
    displayName: 'Test User', lefty: true, handedness: 'left', tuningName: 'drop_d', a4: 442,
    showDegrees: false, bpm: 96, onboarded: true, favorites: ['a-minor-pentatonic'],
    completedLessons: [1, 2], currentDay: 3, streak: 4, lastPracticeDate: '2026-01-02',
    locale: 'de', noteSpelling: 'german',
  }))
}
document.body.textContent = 'stored ' + location.origin + ' ' + localStorage.length
