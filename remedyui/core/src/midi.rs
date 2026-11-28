//! A small Standard MIDI File reader and writer for song import (`src/lib/midi.ts`).

use serde::{Deserialize, Serialize};

use crate::Msg;
use crate::js;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MidiNote {
    pub pitch: i32,
    pub start_tick: i64,
    pub duration_ticks: i64,
    pub velocity: i32,
    pub channel: u8,
    pub track: u32,
}

/// A tempo change at an absolute tick.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MidiTempoEvent {
    pub tick: i64,
    pub bpm: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct TimeSignature {
    pub numerator: u32,
    pub denominator: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MidiParseResult {
    pub format: u16,
    pub ticks_per_quarter: u32,
    pub track_count: u16,
    pub notes: Vec<MidiNote>,
    /// The first tempo, else 120.
    pub tempo_bpm: f64,
    /// Always has an entry at tick 0.
    pub tempo_map: Vec<MidiTempoEvent>,
    pub has_tempo_changes: bool,
    pub time_signature: TimeSignature,
    pub pitch_classes: Vec<i32>,
    /// The file used SMPTE timing; ticks per quarter was forced to 480.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub smpte_division: bool,
}

/// A variable-length quantity with the shipped 32-bit wrap-around (so it can come out
/// negative in a broken file).
fn read_var_len(bytes: &[u8], i: &mut usize) -> i32 {
    let mut value: i32 = 0;
    while let Some(&b) = bytes.get(*i) {
        *i += 1;
        value = (value << 7) | i32::from(b & 0x7f);
        if b & 0x80 == 0 {
            break;
        }
    }
    value
}

fn be16(bytes: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([bytes[at], bytes[at + 1]])
}

fn be32(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// Reads a MIDI file. Broken or truncated tracks end early; they never fail the whole file.
pub fn parse_midi(bytes: &[u8]) -> Result<MidiParseResult, Msg> {
    if bytes.len() < 14 || &bytes[..4] != b"MThd" {
        return Err(Msg::new("Not a MIDI file (missing MThd)"));
    }
    let header_length = be32(bytes, 4) as usize;
    let format = be16(bytes, 8);
    let track_count = be16(bytes, 10);
    let division = be16(bytes, 12);
    let smpte = division & 0x8000 != 0;
    let ticks_per_quarter = if smpte { 480 } else { u32::from(division) };

    let mut o = header_length.saturating_add(8);
    let mut notes = Vec::new();
    let mut tempo_map: Vec<MidiTempoEvent> = Vec::new();
    let mut time_signature = TimeSignature { numerator: 4, denominator: 4 };

    for track in 0..u32::from(track_count) {
        if o.saturating_add(8) > bytes.len() {
            break;
        }
        let is_track = &bytes[o..o + 4] == b"MTrk";
        let length = be32(bytes, o + 4) as usize;
        o += 8;
        if !is_track {
            o = o.saturating_add(length);
            continue;
        }
        let track_end = o.saturating_add(length);
        let data = &bytes[..track_end.min(bytes.len())];
        let at = |k: usize| data.get(k).copied();
        let mut i = o;
        let mut tick: i64 = 0;
        let mut running: u8 = 0;
        // Held notes, in the order first struck: (channel, pitch, start, velocity).
        let mut active: Vec<(u8, u8, i64, u8)> = Vec::new();
        let note = |(channel, pitch, start, velocity): (u8, u8, i64, u8), duration_ticks| MidiNote {
            pitch: pitch.into(),
            start_tick: start,
            duration_ticks,
            velocity: velocity.into(),
            channel,
            track,
        };

        while i < data.len() {
            tick = tick.saturating_add(i64::from(read_var_len(data, &mut i)));
            let Some(first) = at(i) else { break };
            let status = if first < 0x80 {
                running
            } else {
                i += 1;
                running = first;
                first
            };
            let kind = status & 0xf0;
            let channel = status & 0x0f;

            if status == 0xff {
                let meta = at(i);
                i += 1;
                let len = read_var_len(data, &mut i);
                if meta == Some(0x51) && len == 3 {
                    let byte = |k| u32::from(at(k).unwrap_or(0));
                    let us = (byte(i) << 16) | (byte(i + 1) << 8) | byte(i + 2);
                    let bpm = js::round(60_000_000.0 / f64::from(us.max(1))).clamp(20.0, 400.0);
                    tempo_map.push(MidiTempoEvent { tick, bpm });
                } else if meta == Some(0x58)
                    && len >= 2
                    && let (Some(numerator), Some(power)) = (at(i), at(i + 1))
                {
                    time_signature =
                        TimeSignature { numerator: numerator.into(), denominator: 1 << power.min(31) };
                }
                // A negative length would walk backwards for ever.
                let Ok(len) = usize::try_from(len) else { break };
                i = i.saturating_add(len);
            } else if status == 0xf0 || status == 0xf7 {
                let Ok(len) = usize::try_from(read_var_len(data, &mut i)) else { break };
                i = i.saturating_add(len);
            } else if kind == 0x90 || kind == 0x80 {
                let (Some(pitch), Some(velocity)) = (at(i), at(i + 1)) else { break };
                i += 2;
                let held = active.iter().position(|a| a.0 == channel && a.1 == pitch);
                if kind == 0x90 && velocity > 0 {
                    let on = (channel, pitch, tick, velocity);
                    match held {
                        Some(k) => active[k] = on,
                        None => active.push(on),
                    }
                } else if let Some(k) = held {
                    let on = active.remove(k);
                    notes.push(note(on, tick.saturating_sub(on.2).max(1)));
                }
            } else if matches!(kind, 0xa0 | 0xb0 | 0xe0) {
                i += 2;
            } else if matches!(kind, 0xc0 | 0xd0) {
                i += 1;
            } else {
                break;
            }
        }
        // Notes still held at the end last a quarter.
        notes.extend(active.into_iter().map(|on| note(on, ticks_per_quarter.into())));
        o = track_end;
    }

    notes.sort_by_key(|n| (n.start_tick, n.pitch));
    let mut pitch_classes: Vec<i32> = notes.iter().map(|n| n.pitch % 12).collect();
    pitch_classes.sort_unstable();
    pitch_classes.dedup();

    // Sorted, one event per tick (the last wins), starting at tick 0.
    tempo_map.sort_by_key(|e| e.tick);
    let mut map: Vec<MidiTempoEvent> = Vec::with_capacity(tempo_map.len() + 1);
    for event in tempo_map {
        match map.last_mut() {
            Some(last) if last.tick == event.tick => *last = event,
            _ => map.push(event),
        }
    }
    if map.first().is_none_or(|e| e.tick > 0) {
        let bpm = map.first().map_or(120.0, |e| e.bpm);
        map.insert(0, MidiTempoEvent { tick: 0, bpm });
    }
    let tempo_bpm = map[0].bpm;
    let has_tempo_changes = map.iter().any(|e| e.bpm != tempo_bpm);

    Ok(MidiParseResult {
        format,
        ticks_per_quarter,
        track_count,
        notes,
        tempo_bpm,
        tempo_map: map,
        has_tempo_changes,
        time_signature,
        pitch_classes,
        smpte_division: smpte,
    })
}

fn usable_bpm(bpm: f64) -> f64 {
    if bpm == 0.0 || bpm.is_nan() { 120.0 } else { bpm.clamp(20.0, 400.0) }
}

/// Seconds from tick 0 to `tick`, each tempo held until the next. A caller converting many
/// ticks may pass the parser's map as is: it is only sorted when it is out of order.
pub fn ticks_to_seconds(tick: f64, ticks_per_quarter: u32, tempo_map: &[MidiTempoEvent]) -> f64 {
    let tpq = f64::from(if ticks_per_quarter == 0 { 480 } else { ticks_per_quarter });
    let mut sorted;
    let map = if tempo_map.is_sorted_by_key(|e| e.tick) {
        tempo_map
    } else {
        sorted = tempo_map.to_vec();
        sorted.sort_by_key(|e| e.tick);
        &sorted
    };
    // The first tempo (or 120) also covers anything before its own tick.
    let lead = map.first().map_or(120.0, |e| e.bpm);
    let lead = map.first().is_none_or(|e| e.tick > 0).then_some(MidiTempoEvent { tick: 0, bpm: lead });
    let target = tick.max(0.0);
    let mut seconds = 0.0;
    let mut events = lead.into_iter().chain(map.iter().copied()).peekable();
    while let Some(cur) = events.next() {
        let next = events.peek().map_or(f64::INFINITY, |e| e.tick as f64);
        let end = target.min(next);
        if end > cur.tick as f64 {
            seconds += ((end - cur.tick as f64) / tpq) * (60.0 / usable_bpm(cur.bpm));
        }
        if target <= next {
            break;
        }
    }
    seconds
}

/// A tick as beats at one reference tempo, keeping wall-clock spacing across tempo changes.
pub fn ticks_to_beats_warped(
    tick: f64,
    ticks_per_quarter: u32,
    tempo_map: &[MidiTempoEvent],
    reference_bpm: f64,
) -> f64 {
    ticks_to_seconds(tick, ticks_per_quarter, tempo_map) * (usable_bpm(reference_bpm) / 60.0)
}

fn write_var_len(out: &mut Vec<u8>, n: i64) {
    let mut v = n.max(0) as u64;
    let mut bytes = vec![(v & 0x7f) as u8];
    v >>= 7;
    while v > 0 {
        bytes.push((v & 0x7f) as u8 | 0x80);
        v >>= 7;
    }
    out.extend(bytes.iter().rev());
}

/// A note to write, in ticks.
#[derive(Clone, Copy, Debug)]
pub struct SimpleNote {
    pub pitch: f64,
    pub start: f64,
    pub duration: f64,
    /// Default 80.
    pub velocity: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BuildMidiOptions {
    /// Default 480.
    pub ticks_per_quarter: Option<u16>,
    /// Written at tick 0; without it players assume 120.
    pub tempo_bpm: Option<f64>,
    pub time_sig: Option<[u32; 2]>,
}

/// A one-track (type 0) MIDI file.
pub fn build_simple_midi(notes: &[SimpleNote], opts: BuildMidiOptions) -> Vec<u8> {
    let tpq = opts.ticks_per_quarter.unwrap_or(480).max(1);
    let mut events: Vec<(i64, Vec<u8>)> = Vec::new();
    if let Some(bpm) = opts.tempo_bpm.filter(|b| b.is_finite()) {
        let bpm = js::round(bpm).clamp(20.0, 400.0);
        let us = js::round(60_000_000.0 / bpm).max(1.0) as u32;
        events.push((0, vec![0xff, 0x51, 0x03, (us >> 16) as u8, (us >> 8) as u8, us as u8]));
    }
    if let Some([num, den]) = opts.time_sig {
        let or_four = |n: u32| if n == 0 { 4 } else { n.min(32) };
        // The file stores the denominator as a power of two.
        let power = match or_four(den) {
            1 => 0,
            2 => 1,
            8 => 3,
            16 => 4,
            _ => 2,
        };
        events.push((0, vec![0xff, 0x58, 0x04, or_four(num) as u8, power, 24, 8]));
    }
    let mut sorted = notes.to_vec();
    sorted.sort_by(|a, b| a.start.total_cmp(&b.start));
    for n in sorted {
        let start = js::round(n.start).max(0.0) as i64;
        let duration = js::round(n.duration).max(1.0) as i64;
        let pitch = js::round(n.pitch).clamp(0.0, 127.0) as u8;
        let velocity = js::round(n.velocity.unwrap_or(80.0)).clamp(1.0, 127.0) as u8;
        events.push((start, vec![0x90, pitch, velocity]));
        events.push((start.saturating_add(duration), vec![0x80, pitch, 0]));
    }
    events.sort_by_key(|e| (e.0, e.1[0]));

    let mut track = Vec::new();
    let mut last = 0;
    for (tick, bytes) in events {
        write_var_len(&mut track, tick - last);
        last = tick;
        track.extend(bytes);
    }
    track.extend([0x00, 0xff, 0x2f, 0x00]);

    let mut out = b"MThd\0\0\0\x06\0\0\0\x01".to_vec();
    out.extend(tpq.to_be_bytes());
    out.extend(b"MTrk");
    out.extend((track.len() as u32).to_be_bytes());
    out.extend(track);
    out
}
