//! The JavaScript number rules the ported code depends on (`Math.round`, `Math.max`,
//! `parseInt`, `toFixed`, `String(number)`, …).

use std::cmp::Ordering;

/// `Math.round`: halves go towards positive infinity.
pub fn round(x: f64) -> f64 {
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

/// `Math.max` of two numbers (NaN wins).
pub fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b {
        a
    } else {
        b
    }
}

/// `Math.min` of two numbers (NaN wins).
pub fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b {
        a
    } else {
        b
    }
}

/// `Math.max(lo, Math.min(hi, x))`.
pub fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    max(lo, min(hi, x))
}

/// The ordering a `(a, b) => a - b` sort comparator gives. NaN sorts last (JavaScript
/// leaves it to the engine) so the order stays total.
pub fn cmp(a: f64, b: f64) -> Ordering {
    match (a.is_nan(), b.is_nan()) {
        (false, false) => {
            if a < b {
                Ordering::Less
            } else if a > b {
                Ordering::Greater
            } else {
                Ordering::Equal
            }
        }
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
    }
}

/// `Number.prototype.toFixed`: exact decimal value, halves round away from zero.
pub fn to_fixed(x: f64, digits: usize) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.abs() >= 1e21 {
        return num(x);
    }
    let neg = x < 0.0;
    let a = x.abs();
    // Enough digits to print the binary value exactly.
    let bits = a.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i64;
    let e = if exp == 0 { -1074 } else { exp - 1075 };
    let exact_digits = (-e).max(0) as usize;
    let s = format!("{:.*}", exact_digits.max(digits + 1), a);
    let (int_part, frac_part) = s.split_once('.').unwrap_or((s.as_str(), ""));
    let mut kept: Vec<u8> = int_part.bytes().chain(frac_part.bytes().take(digits)).collect();
    let next = frac_part.as_bytes().get(digits).copied().unwrap_or(b'0');
    if next >= b'5' {
        let mut i = kept.len();
        loop {
            if i == 0 {
                kept.insert(0, b'1');
                break;
            }
            i -= 1;
            if kept[i] == b'9' {
                kept[i] = b'0';
            } else {
                kept[i] += 1;
                break;
            }
        }
    }
    let int_len = kept.len() - digits;
    let mut out = String::with_capacity(kept.len() + 2);
    if neg {
        out.push('-');
    }
    out.push_str(std::str::from_utf8(&kept[..int_len]).unwrap_or("0"));
    if digits > 0 {
        out.push('.');
        out.push_str(std::str::from_utf8(&kept[int_len..]).unwrap_or(""));
    }
    out
}

/// `String(number)`.
pub fn num(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if x == 0.0 {
        return "0".into();
    }
    let a = x.abs();
    if (1e-6..1e21).contains(&a) {
        format!("{x}")
    } else {
        let s = format!("{x:e}");
        match s.split_once('e') {
            Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
            _ => s,
        }
    }
}
