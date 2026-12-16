//! Redis release-reference extended precision, independent of the host C ABI.
//! Decimal formatting rounds the exact binary value with ties to even.
use super::invalid;
use rustc_apfloat::{
    Float, FloatConvert, Round, Status,
    ieee::{Double, X87DoubleExtended},
};
use std::{cmp::Ordering, io};
mod fpconv;

pub struct FloatText {
    bytes: [u8; 32],
    length: usize,
}

impl FloatText {
    fn new() -> Self {
        Self {
            bytes: [0; 32],
            length: 0,
        }
    }
    fn append(&mut self, bytes: &[u8]) {
        let end = self.length + bytes.len();
        self.bytes[self.length..end].copy_from_slice(bytes);
        self.length = end;
    }
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(self.as_bytes()).expect("ASCII double representation")
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

impl std::fmt::Write for FloatText {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        if self.length + text.len() > self.bytes.len() {
            return Err(std::fmt::Error);
        }
        self.append(text.as_bytes());
        Ok(())
    }
}

/// Redis double output preserves the reference fpconv digits and notation thresholds.
/// The fixed buffer keeps collection replies allocation-free while formatting.
pub fn format_float(value: f64) -> FloatText {
    use std::fmt::Write;
    let mut out = FloatText::new();
    if !value.is_finite() || value == 0.0 {
        let text = if value.is_nan() {
            "nan"
        } else if value == f64::INFINITY {
            "inf"
        } else if value == f64::NEG_INFINITY {
            "-inf"
        } else if value.is_sign_negative() {
            "-0"
        } else {
            "0"
        };
        out.append(text.as_bytes());
        return out;
    }
    if value.abs() <= (1u64 << 62) as f64 && value.fract() == 0.0 {
        write!(&mut out, "{}", value as i64).expect("integer fits double buffer");
        return out;
    }
    if value.is_sign_negative() {
        out.append(b"-");
    }
    let mut digits = [0; 18];
    let (length, scale) = fpconv::digits(value, &mut digits);
    let digits = &digits[..length];
    let exponent = scale + length as i32 - 1;
    let zeroes = [b'0'; 32];
    if scale >= 0 && exponent.abs() < length as i32 + 7 {
        out.append(digits);
        out.append(&zeroes[..scale as usize]);
    } else if scale < 0 && (scale > -7 || exponent.abs() < 4) {
        let point = exponent + 1;
        if point <= 0 {
            out.append(b"0.");
            out.append(&zeroes[..(-point) as usize]);
            out.append(digits);
        } else {
            let point = point as usize;
            out.append(&digits[..point]);
            out.append(b".");
            out.append(&digits[point..]);
        }
    } else {
        let digits = &digits[..length.min(18 - usize::from(value.is_sign_negative()))];
        out.append(&digits[..1]);
        if digits.len() > 1 {
            out.append(b".");
            out.append(&digits[1..]);
        }
        write!(&mut out, "e{exponent:+}").expect("double exponent fits buffer");
    }
    out
}

/// Parse Redis double syntax, including hexadecimal literals and subnormals.
pub fn parse_float(bytes: &[u8]) -> io::Result<f64> {
    let bad = || invalid("ERR value is not a valid float");
    let text = std::str::from_utf8(bytes).map_err(|_| bad())?;
    let magnitude = text.strip_prefix(['+', '-']).unwrap_or(text);
    if magnitude.eq_ignore_ascii_case("inf") || magnitude.eq_ignore_ascii_case("infinity") {
        return Ok(if text.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        });
    }
    let (hexadecimal, exponent) = validate_literal(magnitude.as_bytes()).ok_or_else(bad)?;
    if hexadecimal {
        let terminated;
        let text = if exponent {
            text
        } else {
            terminated = format!("{text}p0");
            &terminated
        };
        let parsed = Double::from_str_r(text, Round::NearestTiesToEven).map_err(|_| bad())?;
        if parsed.status.contains(Status::OVERFLOW)
            || parsed.status.contains(Status::UNDERFLOW) && parsed.value.is_zero()
        {
            return Err(bad());
        }
        return Ok(f64::from_bits(parsed.value.to_bits() as u64));
    }
    let value = text.parse::<f64>().map_err(|_| bad())?;
    let mantissa = magnitude.split(['e', 'E']).next().unwrap_or_default();
    let nonzero = mantissa.bytes().any(|byte| matches!(byte, b'1'..=b'9'));
    if (!value.is_finite() || value == 0.0 && nonzero) && !decimal_fast_range(magnitude) {
        return Err(bad());
    }
    Ok(value)
}

// Redis 8.12's bounded decimal conversion returns rounded zero/infinity
// directly. Its libc fallback rejects the same results after ERANGE.
fn decimal_fast_range(text: &str) -> bool {
    let mut parts = text.split(['e', 'E']);
    let mantissa = parts.next().unwrap_or_default();
    let exponent = match parts.next().unwrap_or("0").parse::<i64>() {
        Ok(exponent) => exponent,
        Err(_) => return false,
    };
    let fractional = mantissa.find('.').map_or(0, |dot| mantissa.len() - dot - 1);
    let significant = mantissa
        .bytes()
        .filter(|byte| *byte != b'.')
        .skip_while(|byte| *byte == b'0')
        .count();
    significant <= 19
        && exponent
            .checked_sub(fractional as i64)
            .is_some_and(|power| (-342..=308).contains(&power))
}

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct LongDouble(X87DoubleExtended);

impl LongDouble {
    pub const ZERO: Self = Self(X87DoubleExtended::ZERO);
    pub fn largest() -> Self {
        Self(X87DoubleExtended::largest())
    }
    pub fn negated(self) -> Self {
        Self(-self.0)
    }
    pub fn minus(self, other: Self) -> Self {
        Self((self.0 - other.0).value)
    }

    pub fn parse(bytes: &[u8]) -> io::Result<Self> {
        let bad = || invalid("ERR value is not a valid float");
        if bytes.is_empty()
            || bytes.len() >= 5120
            || bytes
                .iter()
                .any(|byte| byte.is_ascii_whitespace() || *byte == 0)
        {
            return Err(bad());
        }
        let input = std::str::from_utf8(bytes).map_err(|_| bad())?;
        let bare = input.strip_prefix(['+', '-']).unwrap_or(input);
        if bare.eq_ignore_ascii_case("inf") || bare.eq_ignore_ascii_case("infinity") {
            let value = X87DoubleExtended::INFINITY;
            return Ok(Self(if input.starts_with('-') {
                -value
            } else {
                value
            }));
        }
        let (hexadecimal, exponent) = validate_literal(bare.as_bytes()).ok_or_else(bad)?;
        let terminated;
        let input = if hexadecimal && !exponent {
            terminated = format!("{input}p0");
            terminated.as_str()
        } else {
            input
        };
        let parsed =
            X87DoubleExtended::from_str_r(input, Round::NearestTiesToEven).map_err(|_| bad())?;
        if parsed.value.is_nan()
            || parsed.status.contains(Status::OVERFLOW)
            || parsed.status.contains(Status::UNDERFLOW) && parsed.value.is_zero()
        {
            return Err(bad());
        }
        Ok(Self(parsed.value))
    }
    pub fn from_f64(value: f64) -> Self {
        Self(
            Double::from_bits(u128::from(value.to_bits()))
                .convert(&mut false)
                .value,
        )
    }
    pub fn is_finite(self) -> bool {
        self.0.is_finite()
    }
    pub fn plus(self, other: Self) -> Self {
        Self((self.0 + other.0).value)
    }
    pub fn times(self, other: Self) -> Self {
        Self((self.0 * other.0).value)
    }
    pub fn ceil_integer(self) -> Option<i64> {
        let result = self.0.to_i128_r(64, Round::TowardPositive, &mut false);
        (!result.status.contains(Status::INVALID_OP)).then_some(result.value as i64)
    }
    pub fn integer(self) -> Option<i64> {
        let result = self.0.to_i128(64);
        (!result.status.contains(Status::INVALID_OP)).then_some(result.value as i64)
    }
    fn parts(self) -> (u128, i32) {
        let bits = self.0.to_bits();
        let exponent = ((bits >> 64) & 0x7fff) as i32;
        (bits & u128::from(u64::MAX), exponent.max(1) - 16383 - 63)
    }
    fn special(self) -> Option<String> {
        if self.0.is_nan() {
            Some("nan".into())
        } else if !self.0.is_finite() {
            Some(if self.0.is_negative() { "-inf" } else { "inf" }.into())
        } else {
            None
        }
    }
    pub fn human(self) -> String {
        if let Some(text) = self.special() {
            return text;
        }
        let (mantissa, exponent) = self.parts();
        let scaled = mantissa * 762_939_453_125u128; // 5^17
        let shift = exponent + 17;
        let digits = if shift >= 0 {
            decimal_digits(scaled, 2, shift as usize)
        } else {
            let shift = (-shift) as u32;
            let rounded = if shift >= 128 {
                0
            } else {
                let whole = scaled >> shift;
                let tail = scaled & ((1u128 << shift) - 1);
                let half = 1u128 << (shift - 1);
                whole + u128::from(tail > half || tail == half && whole & 1 != 0)
            };
            rounded.to_string()
        };
        let at = digits.len() as i32 - 17;
        let mut text = fixed(&digits, at);
        trim_fraction(&mut text);
        if self.0.is_negative() && text != "0" {
            text.insert(0, '-');
        }
        text
    }
    pub fn automatic(self) -> String {
        if let Some(text) = self.special() {
            return text;
        }
        let (mantissa, exponent) = self.parts();
        if mantissa == 0 {
            return if self.0.is_negative() { "-0" } else { "0" }.into();
        }
        let mut digits = decimal_digits(
            mantissa,
            if exponent < 0 { 5 } else { 2 },
            exponent.unsigned_abs() as usize,
        )
        .into_bytes();
        let mut point = digits.len() as i32 + exponent.min(0);
        if digits.len() > 17 {
            let up = match digits[17].cmp(&b'5') {
                Ordering::Greater => true,
                Ordering::Less => false,
                Ordering::Equal => {
                    digits[18..].iter().any(|digit| *digit != b'0') || (digits[16] - b'0') & 1 != 0
                }
            };
            digits.truncate(17);
            if up {
                let mut carry = true;
                for digit in digits.iter_mut().rev() {
                    if *digit == b'9' {
                        *digit = b'0';
                    } else {
                        *digit += 1;
                        carry = false;
                        break;
                    }
                }
                if carry {
                    digits[0] = b'1';
                    point += 1;
                }
            }
        }
        while digits.len() > 1 && digits.last() == Some(&b'0') {
            digits.pop();
        }
        let digits = String::from_utf8(digits).unwrap();
        let exponent = point - 1;
        let mut text = if !(-4..17).contains(&exponent) {
            let mantissa = if digits.len() == 1 {
                digits
            } else {
                format!("{}.{}", &digits[..1], &digits[1..])
            };
            format!(
                "{mantissa}e{}{exponent:02}",
                if exponent < 0 { "-" } else { "+" },
                exponent = exponent.unsigned_abs()
            )
        } else {
            fixed(&digits, point)
        };
        if self.0.is_negative() {
            text.insert(0, '-');
        }
        text
    }
}

fn fixed(digits: &str, point: i32) -> String {
    if point <= 0 {
        format!("0.{}{digits}", "0".repeat((-point) as usize))
    } else if point as usize >= digits.len() {
        format!("{digits}{}", "0".repeat(point as usize - digits.len()))
    } else {
        format!(
            "{}.{}",
            &digits[..point as usize],
            &digits[point as usize..]
        )
    }
}
fn trim_fraction(text: &mut String) {
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
}
fn decimal_digits(mut number: u128, base: u64, mut exponent: usize) -> String {
    if number == 0 {
        return "0".into();
    }
    let mut limbs = Vec::new();
    while number != 0 {
        limbs.push((number % 1_000_000_000) as u32);
        number /= 1_000_000_000;
    }
    let quantum = if base == 2 { 29 } else { 12 };
    while exponent != 0 {
        let step = exponent.min(quantum);
        let factor = base.pow(step as u32);
        exponent -= step;
        let mut carry = 0;
        for limb in &mut limbs {
            let value = u64::from(*limb) * factor + carry;
            *limb = (value % 1_000_000_000) as u32;
            carry = value / 1_000_000_000;
        }
        while carry != 0 {
            limbs.push((carry % 1_000_000_000) as u32);
            carry /= 1_000_000_000;
        }
    }
    let mut text = limbs.pop().unwrap().to_string();
    use std::fmt::Write;
    for limb in limbs.iter().rev() {
        write!(&mut text, "{limb:09}").unwrap();
    }
    text
}

// strtold consumes a complete decimal or hexadecimal literal. APFloat accepts
// an empty exponent, so validate that grammar before numeric conversion.
fn validate_literal(mut raw: &[u8]) -> Option<(bool, bool)> {
    let hexadecimal = raw.starts_with(b"0x") || raw.starts_with(b"0X");
    if hexadecimal {
        raw = &raw[2..];
    }
    let (mut point, mut digits, mut position) = (false, 0, 0);
    while let Some(&byte) = raw.get(position) {
        if byte.is_ascii_digit() || hexadecimal && byte.is_ascii_hexdigit() {
            digits += 1;
        } else if byte == b'.' && !point {
            point = true;
        } else {
            break;
        }
        position += 1;
    }
    if digits == 0 {
        return None;
    }
    let tail = &raw[position..];
    if tail.is_empty() {
        return Some((hexadecimal, false));
    }
    let marker = if hexadecimal { b'p' } else { b'e' };
    if tail[0].to_ascii_lowercase() != marker {
        return None;
    }
    let exponent = tail[1..]
        .strip_prefix(b"+")
        .or_else(|| tail[1..].strip_prefix(b"-"))
        .unwrap_or(&tail[1..]);
    (!exponent.is_empty() && exponent.iter().all(u8::is_ascii_digit)).then_some((hexadecimal, true))
}

#[cfg(test)]
mod tests {
    use super::format_float;

    #[test]
    fn double_notation_matches_reference_boundaries_and_round_trips() {
        for (value, expected) in [
            (f64::from_bits(1), "5e-324"),
            (0.00001, "0.00001"),
            (0.0000100001, "1.00001e-5"),
            (0.0000001, "1e-7"),
            (1e18, "1000000000000000000"),
            (9e18, "9e+18"),
            (-0.0, "-0"),
        ] {
            assert_eq!(format_float(value).as_str(), expected);
        }
        let mut bits = 0x7d83_22c9_17a5_5f01u64;
        for _ in 0..20_000 {
            bits ^= bits << 13;
            bits ^= bits >> 7;
            bits ^= bits << 17;
            let value = f64::from_bits(bits);
            if value.is_finite() {
                let text = format_float(value);
                assert_eq!(text.as_str().parse::<f64>().unwrap().to_bits(), bits);
            }
        }
    }
}
