//! The few JavaScript number rules the ported code depends on.

/// `Math.round`: halves go towards positive infinity.
pub(crate) fn round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// `Math.round` into an integer, held within a million either way so later sums cannot
/// overflow (no pitch, fret or string number is anywhere near that).
pub(crate) fn round_i32(x: f64) -> i32 {
    round(x).clamp(-1e6, 1e6) as i32
}

/// `parseInt(text, 10)`; `None` is `NaN`. Held within ±1e12.
pub(crate) fn parse_int(text: &str) -> Option<i64> {
    let t = text.trim_start();
    let (sign, t) = match t.as_bytes().first() {
        Some(b'-') => (-1, &t[1..]),
        Some(b'+') => (1, &t[1..]),
        _ => (1, t),
    };
    let mut value: i64 = 0;
    let mut any = false;
    for d in t.bytes().take_while(u8::is_ascii_digit) {
        any = true;
        value = (value * 10 + i64::from(d - b'0')).min(1_000_000_000_000);
    }
    any.then_some(sign * value)
}

/// `parseFloat(text)`; `None` is `NaN` (and `Infinity`, which every caller rejects).
pub(crate) fn parse_float(text: &str) -> Option<f64> {
    let t = text.trim_start();
    let b = t.as_bytes();
    let digits = |mut i: usize| {
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        i
    };
    let start = usize::from(matches!(b.first(), Some(b'+' | b'-')));
    let mut end = digits(start);
    let mut count = end - start;
    if b.get(end) == Some(&b'.') {
        let after = digits(end + 1);
        count += after - end - 1;
        end = after;
    }
    if count == 0 {
        return None;
    }
    if matches!(b.get(end), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(b.get(end + 1), Some(b'+' | b'-')));
        let after = digits(end + 1 + sign);
        if after > end + 1 + sign {
            end = after;
        }
    }
    t[..end].parse::<f64>().ok().filter(|n| n.is_finite())
}

/// `name.replace(/\.\w+$/, '')`.
pub(crate) fn strip_extension(name: &str) -> &str {
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    match name.rfind('.') {
        Some(dot) if dot + 1 < name.len() && name[dot + 1..].bytes().all(word) => &name[..dot],
        _ => name,
    }
}
