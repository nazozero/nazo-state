//! RESP number rendering shared by optional numeric modules.
use super::RespVersion;

// RESP2 uses the module's sample formatter; RESP3 delegates doubles to Redis.
pub(super) fn number_text(value: f64, ver: RespVersion) -> String {
    if value == 0. || !value.is_finite() {
        return if value.is_nan() && ver == RespVersion::Resp3 {
            "nan".into()
        } else {
            value.to_string()
        };
    }
    if ver == RespVersion::Resp3 && value.abs() <= (i64::MAX / 2) as f64 && value.fract() == 0. {
        return (value as i64).to_string();
    }
    let scientific = format!("{value:e}");
    let (significand, exp) = scientific
        .split_once('e')
        .expect("finite scientific format");
    let exponent: i32 = exp.parse().expect("formatted exponent");
    let digits = significand.bytes().filter(u8::is_ascii_digit).count() as i32;
    let decimal_shift = exponent + 1 - digits;
    match ver {
        RespVersion::Resp2 if exponent < 0 || exponent >= 16 && decimal_shift > 0 => {
            format!("{significand}E{exponent}")
        }
        RespVersion::Resp3
            if !(decimal_shift >= 0 && exponent.abs() < digits + 7
                || decimal_shift < 0 && (decimal_shift > -7 || exponent.abs() < 4)) =>
        {
            format!("{significand}e{exponent:+}")
        }
        _ => value.to_string(),
    }
}
