//! JavaScript number semantics: `String(n)`, `Number(s)`, `parseInt`, `parseFloat`,
//! `Number.isSafeInteger` and `Number.prototype.toFixed`.
//!
//! No TypeScript file is ported here; every function replaces a JavaScript built-in that the
//! TypeScript code calls on numbers. Test vectors were observed with `bun`
//! (`lanes/f03/obs_number.mjs`). Where the ECMAScript text allows an implementation to
//! approximate (`parseInt` of more than 20 significant digits) this module is exact, which is
//! what the engines do for the radixes in use.

/// `Number.MAX_SAFE_INTEGER` (2^53 - 1).
pub const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// True for the characters JavaScript trims in `Number(s)`, `parseInt` and `parseFloat`: the
/// ECMAScript `WhiteSpace` and `LineTerminator` productions. This is not
/// [`char::is_whitespace`]: it includes U+FEFF and excludes U+0085.
pub fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// `String(n)` for a JavaScript number: the shortest digit string that round-trips, positional
/// notation for decimal exponents from -7 to 20, exponent notation (`1e+21`, `1e-7`) outside,
/// `0` for both zeros, `NaN`, `Infinity` and `-Infinity`.
pub fn to_js_string(n: f64) -> String {
    if n.is_nan() {
        return "NaN".to_owned();
    }
    if n == 0.0 {
        return "0".to_owned();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    let mut out = String::with_capacity(26);
    if n < 0.0 {
        out.push('-');
    }
    // `{:e}` prints the shortest digit string that round-trips, as `d.ddde<exp>`.
    let scientific = format!("{:e}", n.abs());
    let (mantissa, exponent) = scientific
        .split_once('e')
        .unwrap_or((scientific.as_str(), "0"));
    let exp10: i32 = exponent.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let k = i32::try_from(digits.len()).unwrap_or(i32::MAX);
    // The value is 0.<digits> * 10^point (the `n` of the ECMAScript algorithm).
    let point = exp10 + 1;
    if k <= point && point <= 21 {
        out.push_str(&digits);
        out.extend(std::iter::repeat_n(
            '0',
            usize::try_from(point - k).unwrap_or(0),
        ));
    } else if 0 < point && point <= 21 {
        let split = usize::try_from(point).unwrap_or(0);
        out.push_str(&digits[..split]);
        out.push('.');
        out.push_str(&digits[split..]);
    } else if -6 < point && point <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n(
            '0',
            usize::try_from(-point).unwrap_or(0),
        ));
        out.push_str(&digits);
    } else {
        let exponent = point - 1;
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if exponent < 0 { '-' } else { '+' });
        out.push_str(&exponent.unsigned_abs().to_string());
    }
    out
}

/// `Number.isSafeInteger(n)`: an integer whose magnitude is at most 2^53 - 1.
pub fn is_safe_integer(n: f64) -> bool {
    n.is_finite() && n.fract() == 0.0 && n.abs() <= MAX_SAFE_INTEGER
}

/// `Number.isInteger(n)`.
pub fn is_integer(n: f64) -> bool {
    n.is_finite() && n.fract() == 0.0
}

fn digit_value(byte: u8) -> Option<u32> {
    match byte {
        b'0'..=b'9' => Some(u32::from(byte - b'0')),
        b'a'..=b'z' => Some(u32::from(byte - b'a') + 10),
        b'A'..=b'Z' => Some(u32::from(byte - b'A') + 10),
        _ => None,
    }
}

/// 2^`exponent`, or infinity past the largest finite power of two.
fn pow2(exponent: u32) -> f64 {
    if exponent > 1023 {
        f64::INFINITY
    } else {
        f64::from_bits((u64::from(exponent) + 1023) << 52)
    }
}

/// The correctly rounded (to nearest, ties to even) f64 of the integer in `limbs`
/// (little-endian base 2^32, no leading zero limb).
fn big_to_f64(limbs: &[u32]) -> f64 {
    let Some(&top_limb) = limbs.last() else {
        return 0.0;
    };
    let bit_len = (limbs.len() as u64 - 1) * 32 + u64::from(32 - top_limb.leading_zeros());
    if bit_len <= 64 {
        let mut value: u64 = 0;
        for (index, limb) in limbs.iter().enumerate() {
            value |= u64::from(*limb) << (32 * index);
        }
        return value as f64;
    }
    let shift = bit_len - 64;
    let word = usize::try_from(shift / 32).unwrap_or(usize::MAX);
    let offset = (shift % 32) as u32;
    let limb_at = |index: usize| u128::from(limbs.get(index).copied().unwrap_or(0));
    let window = limb_at(word) | (limb_at(word + 1) << 32) | (limb_at(word + 2) << 64);
    let mut top = ((window >> offset) & u128::from(u64::MAX)) as u64;
    let below_word = limbs[..word.min(limbs.len())].iter().any(|limb| *limb != 0);
    let below_offset = offset > 0 && (limbs[word] & ((1u32 << offset) - 1)) != 0;
    if below_word || below_offset {
        // A set bit below the 64 kept bits only has to break ties, so it can live in bit 0.
        top |= 1;
    }
    (top as f64) * pow2(u32::try_from(shift).unwrap_or(u32::MAX))
}

/// The value of `digits` (ASCII alphanumerics, each already below `radix`) read in `radix`,
/// correctly rounded.
fn digits_to_f64(digits: &[u8], radix: u32) -> f64 {
    let start = digits
        .iter()
        .position(|&b| b != b'0')
        .unwrap_or(digits.len());
    let digits = &digits[start..];
    if digits.is_empty() {
        return 0.0;
    }
    // At least 1100 significant digits in any radix of 2 or more is at least 2^1099.
    if digits.len() > 1100 {
        return f64::INFINITY;
    }
    let mut limbs: Vec<u32> = vec![0];
    for &byte in digits {
        let mut carry = u64::from(digit_value(byte).unwrap_or(0));
        for limb in &mut limbs {
            let product = u64::from(*limb) * u64::from(radix) + carry;
            *limb = (product & 0xFFFF_FFFF) as u32;
            carry = product >> 32;
        }
        if carry > 0 {
            limbs.push(carry as u32);
        }
    }
    big_to_f64(&limbs)
}

/// Byte length of the longest prefix of `s` that is a `StrDecimalLiteral` (optional sign, then
/// `Infinity`, or digits with an optional fraction and exponent, or a fraction alone), or 0.
fn scan_decimal_literal(s: &str) -> usize {
    let bytes = s.as_bytes();
    let count_digits = |from: usize| {
        bytes[from..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    let mut index = 0;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        index = 1;
    }
    if bytes[index..].starts_with(b"Infinity") {
        return index + 8;
    }
    let integer_digits = count_digits(index);
    index += integer_digits;
    if bytes.get(index) == Some(&b'.') {
        let fraction_digits = count_digits(index + 1);
        if integer_digits == 0 && fraction_digits == 0 {
            return 0;
        }
        index += 1 + fraction_digits;
    } else if integer_digits == 0 {
        return 0;
    }
    if matches!(bytes.get(index), Some(b'e' | b'E')) {
        let mut exponent = index + 1;
        if matches!(bytes.get(exponent), Some(b'+' | b'-')) {
            exponent += 1;
        }
        let exponent_digits = count_digits(exponent);
        if exponent_digits > 0 {
            index = exponent + exponent_digits;
        }
    }
    index
}

/// The f64 of a text that [`scan_decimal_literal`] accepted in full.
fn decimal_to_f64(text: &str) -> f64 {
    let (negative, body) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let magnitude = if body == "Infinity" {
        f64::INFINITY
    } else {
        body.parse::<f64>().unwrap_or(f64::NAN)
    };
    if negative { -magnitude } else { magnitude }
}

/// `Number(s)` for a string: surrounding JavaScript whitespace is trimmed, the empty string is 0,
/// `0x`, `0o` and `0b` literals (no sign) are read in their radix, decimal literals may have a
/// sign, a fraction and an exponent, `Infinity` is accepted with a sign, and anything else
/// (digit separators, `1px`, `NaN` spelled any way) is `NaN`.
pub fn parse_js_number(s: &str) -> f64 {
    let trimmed = s.trim_matches(is_js_whitespace);
    if trimmed.is_empty() {
        return 0.0;
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0] == b'0' {
        let radix = match bytes[1] {
            b'x' | b'X' => 16,
            b'o' | b'O' => 8,
            b'b' | b'B' => 2,
            _ => 0,
        };
        if radix != 0 {
            let digits = &bytes[2..];
            let valid = !digits.is_empty()
                && digits
                    .iter()
                    .all(|&b| digit_value(b).is_some_and(|d| d < radix));
            return if valid {
                digits_to_f64(digits, radix)
            } else {
                f64::NAN
            };
        }
    }
    if scan_decimal_literal(trimmed) == trimmed.len() {
        decimal_to_f64(trimmed)
    } else {
        f64::NAN
    }
}

/// `parseInt(s, radix)`. A `radix` of 0 is JavaScript's "undefined": 10, or 16 when the digits
/// start with `0x`. A radix outside 2..=36 gives `NaN`. Leading whitespace and a sign are
/// accepted, parsing stops at the first character that is not a digit of the radix, and no digit
/// at all gives `NaN`. `parseInt("-0")` is negative zero.
pub fn parse_int(s: &str, radix: i32) -> f64 {
    let trimmed = s.trim_start_matches(is_js_whitespace);
    let (negative, unsigned) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    let mut radix = radix;
    let mut strip_prefix = true;
    if radix == 0 {
        radix = 10;
    } else {
        if !(2..=36).contains(&radix) {
            return f64::NAN;
        }
        if radix != 16 {
            strip_prefix = false;
        }
    }
    let mut body = unsigned;
    if strip_prefix && (body.starts_with("0x") || body.starts_with("0X")) {
        body = &body[2..];
        radix = 16;
    }
    let radix = u32::try_from(radix).unwrap_or(10);
    let valid = body
        .bytes()
        .take_while(|&b| digit_value(b).is_some_and(|d| d < radix))
        .count();
    if valid == 0 {
        return f64::NAN;
    }
    let value = digits_to_f64(&body.as_bytes()[..valid], radix);
    if negative { -value } else { value }
}

/// `parseFloat(s)`: leading whitespace is skipped and the longest prefix that is a decimal
/// literal (or `Infinity`, signed or not) is read; `0x` is not special; no prefix gives `NaN`.
pub fn parse_float(s: &str) -> f64 {
    let trimmed = s.trim_start_matches(is_js_whitespace);
    match scan_decimal_literal(trimmed) {
        0 => f64::NAN,
        length => decimal_to_f64(&trimmed[..length]),
    }
}

/// Number of digits after the decimal point in the exact decimal expansion of a finite,
/// non-negative f64.
fn exact_fraction_digits(magnitude: f64) -> usize {
    if magnitude == 0.0 {
        return 0;
    }
    let bits = magnitude.to_bits();
    let exponent_bits = ((bits >> 52) & 0x7ff) as i64;
    let fraction_bits = bits & ((1u64 << 52) - 1);
    let (mantissa, exponent) = if exponent_bits == 0 {
        (fraction_bits, -1074_i64)
    } else {
        (fraction_bits | (1u64 << 52), exponent_bits - 1075)
    };
    // The value is `odd * 2^(exponent + trailing)`; a negative power of two of `d` bits has
    // exactly `d` decimal digits after the point.
    let exponent = exponent + i64::from(mantissa.trailing_zeros());
    usize::try_from(-exponent).unwrap_or(0)
}

/// `n.toFixed(digits)` (digits 0..=100; larger values are treated as 100). The decimal value
/// of the f64 is rounded exactly, with ties going away from zero, so `(0.125).toFixed(2)` is
/// `0.13` and `(1.005).toFixed(2)` is `1.00`. Values of magnitude 1e21 or more print as
/// `String(n)`; `NaN` prints `NaN`; a negative number keeps its sign even when it rounds to zero
/// (`(-0.0001).toFixed(2)` is `-0.00`) while negative zero does not.
pub fn to_fixed(n: f64, digits: usize) -> String {
    let digits = digits.min(100);
    if n.is_nan() {
        return "NaN".to_owned();
    }
    if n.abs() >= 1e21 {
        return to_js_string(n);
    }
    let negative = n < 0.0;
    let magnitude = n.abs();
    let exact = format!("{:.*}", exact_fraction_digits(magnitude), magnitude);
    let (integer_part, fraction_part) = exact.split_once('.').unwrap_or((exact.as_str(), ""));
    let mut integer_len = integer_part.len();
    let mut text: Vec<u8> = integer_part.bytes().collect();
    text.extend(fraction_part.bytes().take(digits));
    text.resize(integer_len + digits, b'0');
    let round_up = fraction_part
        .as_bytes()
        .get(digits)
        .is_some_and(|&d| d >= b'5');
    if round_up {
        let mut carry = true;
        for byte in text.iter_mut().rev() {
            if *byte == b'9' {
                *byte = b'0';
            } else {
                *byte += 1;
                carry = false;
                break;
            }
        }
        if carry {
            text.insert(0, b'1');
            integer_len += 1;
        }
    }
    let mut out = String::with_capacity(text.len() + 2);
    if negative {
        out.push('-');
    }
    out.extend(text[..integer_len].iter().map(|&b| char::from(b)));
    if digits > 0 {
        out.push('.');
        out.extend(text[integer_len..].iter().map(|&b| char::from(b)));
    }
    out
}

/// The `serde_json::Number` a JavaScript number serializes as: an integer-valued number within
/// the safe range becomes an integer (`14`, never `14.0`; `-0` becomes `0`), every other finite
/// number stays a float, and `NaN` or an infinity has no JSON form (`None`). Use it for values
/// produced by arithmetic, so that they compare and print like the JavaScript results.
pub fn canonical(n: f64) -> Option<serde_json::Number> {
    if !n.is_finite() {
        return None;
    }
    if is_safe_integer(n) {
        // The cast is exact: `is_safe_integer` bounds the magnitude by 2^53 - 1.
        return Some(serde_json::Number::from(n as i64));
    }
    serde_json::Number::from_f64(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compares an f64 with what JavaScript's `String(v)` printed; "-0" marks negative zero.
    fn assert_js(actual: f64, expected: &str, context: &str) {
        if expected == "-0" {
            assert!(
                actual == 0.0 && actual.is_sign_negative(),
                "{context}: expected -0, got {actual:?}"
            );
        } else {
            assert_eq!(to_js_string(actual), expected, "{context}");
            if expected != "NaN" && actual != 0.0 {
                assert_eq!(
                    actual.is_sign_negative(),
                    expected.starts_with('-'),
                    "{context}: sign"
                );
            }
        }
    }

    #[test]
    fn to_js_string_matches_observed_javascript() {
        let vectors: &[(&str, f64, &str)] = &[
            ("0", 0.0, "0"),
            ("-0.0", -0.0, "0"),
            ("1", 1.0, "1"),
            ("-1", -1.0, "-1"),
            ("0.5", 0.5, "0.5"),
            ("0.1", 0.1, "0.1"),
            ("0.1+0.2", 0.1 + 0.2, "0.30000000000000004"),
            ("0.3", 0.3, "0.3"),
            ("1/3", 1.0 / 3.0, "0.3333333333333333"),
            ("2/3", 2.0 / 3.0, "0.6666666666666666"),
            ("100", 100.0, "100"),
            ("123456789", 123456789.0, "123456789"),
            ("1e20", 1e20, "100000000000000000000"),
            ("1e21", 1e21, "1e+21"),
            ("1.5e21", 1.5e21, "1.5e+21"),
            (
                "123456789012345680000",
                123456789012345680000.0,
                "123456789012345680000",
            ),
            ("1e-6", 1e-6, "0.000001"),
            ("1e-7", 1e-7, "1e-7"),
            ("1.5e-7", 1.5e-7, "1.5e-7"),
            ("0.0000015", 0.0000015, "0.0000015"),
            ("123e-20", 123e-20, "1.23e-18"),
            ("max", 1.7976931348623157e308, "1.7976931348623157e+308"),
            ("min subnormal", 5e-324, "5e-324"),
            (
                "min normal",
                2.2250738585072014e-308,
                "2.2250738585072014e-308",
            ),
            ("2^53-1", 9007199254740991.0, "9007199254740991"),
            ("2^53", 9007199254740992.0, "9007199254740992"),
            ("2^53+1", 9007199254740993.0, "9007199254740992"),
            ("1e15", 1e15, "1000000000000000"),
            ("1e16", 1e16, "10000000000000000"),
            (
                "12345678901234567890",
                12345678901234567890.0,
                "12345678901234567000",
            ),
            ("4.35", 4.35, "4.35"),
            ("0.1*3", 0.1 * 3.0, "0.30000000000000004"),
            ("1.005", 1.005, "1.005"),
            ("255/256", 255.0 / 256.0, "0.99609375"),
            ("-1e21", -1e21, "-1e+21"),
            ("-1e-7", -1e-7, "-1e-7"),
            (
                "1.2345678901234567e-10",
                1.2345678901234567e-10,
                "1.2345678901234568e-10",
            ),
            ("4.9e-324", 4.9e-324, "5e-324"),
            ("1e300", 1e300, "1e+300"),
            ("0.00001234", 0.00001234, "0.00001234"),
            (
                "999999999999999900000",
                999999999999999900000.0,
                "999999999999999900000",
            ),
            ("1e22", 1e22, "1e+22"),
            ("6.02214076e23", 6.02214076e23, "6.02214076e+23"),
            ("-123.456", -123.456, "-123.456"),
            ("1e100", 1e100, "1e+100"),
            ("NaN", f64::NAN, "NaN"),
            ("inf", f64::INFINITY, "Infinity"),
            ("-inf", f64::NEG_INFINITY, "-Infinity"),
        ];
        for (name, value, expected) in vectors {
            assert_eq!(&to_js_string(*value), expected, "{name}");
        }
    }

    #[test]
    fn safe_integers() {
        assert!(is_safe_integer(0.0));
        assert!(is_safe_integer(-0.0));
        assert!(is_safe_integer(9007199254740991.0));
        assert!(is_safe_integer(-9007199254740991.0));
        assert!(!is_safe_integer(9007199254740992.0));
        assert!(!is_safe_integer(1.5));
        assert!(!is_safe_integer(f64::NAN));
        assert!(!is_safe_integer(f64::INFINITY));
        assert!(is_integer(9007199254740992.0));
        assert!(!is_integer(0.5));
        assert!(!is_integer(f64::INFINITY));
    }

    #[test]
    fn parse_js_number_matches_observed_javascript() {
        let vectors: &[(&str, &str)] = &[
            ("", "0"),
            (" ", "0"),
            ("  42  ", "42"),
            ("\t\n42\r\n", "42"),
            ("\u{a0}42\u{a0}", "42"),
            ("\u{feff}42", "42"),
            ("\u{200b}42", "NaN"),
            ("42px", "NaN"),
            ("0x1F", "31"),
            ("0X1f", "31"),
            ("0b101", "5"),
            ("0B11", "3"),
            ("0o17", "15"),
            ("0O17", "15"),
            ("-0x1F", "NaN"),
            ("+0x1F", "NaN"),
            ("0x", "NaN"),
            ("0xg", "NaN"),
            ("1e3", "1000"),
            ("1E3", "1000"),
            ("1e+3", "1000"),
            ("1e-3", "0.001"),
            ("1e", "NaN"),
            ("e3", "NaN"),
            (".5", "0.5"),
            ("5.", "5"),
            (".", "NaN"),
            ("-.5", "-0.5"),
            ("+.5", "0.5"),
            ("+5", "5"),
            ("-5", "-5"),
            ("--5", "NaN"),
            ("Infinity", "Infinity"),
            ("+Infinity", "Infinity"),
            ("-Infinity", "-Infinity"),
            ("infinity", "NaN"),
            ("INFINITY", "NaN"),
            ("NaN", "NaN"),
            ("nan", "NaN"),
            ("1_000", "NaN"),
            ("1,000", "NaN"),
            ("0.0000001", "1e-7"),
            ("00012", "12"),
            ("-0", "-0"),
            ("1e400", "Infinity"),
            ("-1e400", "-Infinity"),
            ("1e-400", "0"),
            ("0xffffffffffffffffffff", "1.2089258196146292e+24"),
            (
                "0b111111111111111111111111111111111111111111111111111111111111",
                "1152921504606847000",
            ),
            ("12345678901234567890123", "1.2345678901234568e+22"),
            ("1.7976931348623159e308", "Infinity"),
            ("9007199254740993", "9007199254740992"),
            ("0.1e1", "1"),
            ("1 2", "NaN"),
            ("\u{661}\u{662}\u{663}", "NaN"),
            ("0.5e", "NaN"),
            ("5e+", "NaN"),
            ("0b2", "NaN"),
            ("0o8", "NaN"),
            ("\u{2028} 7 \u{2029}", "7"),
            ("\u{85}7", "NaN"),
            ("7\u{85}", "NaN"),
        ];
        for (input, expected) in vectors {
            assert_js(
                parse_js_number(input),
                expected,
                &format!("Number({input:?})"),
            );
        }
    }

    #[test]
    fn parse_int_matches_observed_javascript() {
        let long_ones = "1".repeat(400);
        let vectors: &[(&str, i32, &str)] = &[
            ("42", 0, "42"),
            ("  42  ", 0, "42"),
            ("42px", 0, "42"),
            ("-42", 0, "-42"),
            ("+42", 0, "42"),
            ("0x1F", 0, "31"),
            ("0x1F", 16, "31"),
            ("0x1F", 10, "0"),
            ("1F", 16, "31"),
            ("-0x1F", 0, "-31"),
            ("0", 0, "0"),
            ("-0", 0, "-0"),
            ("", 0, "NaN"),
            ("abc", 0, "NaN"),
            ("12", 2, "1"),
            ("101", 2, "5"),
            ("z", 36, "35"),
            ("Z", 36, "35"),
            ("zz", 36, "1295"),
            ("10", 37, "NaN"),
            ("10", 1, "NaN"),
            ("10", 0, "10"),
            ("10", -1, "NaN"),
            ("9007199254740993", 10, "9007199254740992"),
            (
                "123456789012345678901234567890",
                10,
                "1.2345678901234568e+29",
            ),
            ("ffffffffffffffffffff", 16, "1.2089258196146292e+24"),
            ("zzzzzzzzzzzzzzzzzzzz", 36, "1.3367494538843734e+31"),
            ("1.9", 0, "1"),
            ("3e2", 0, "3"),
            ("0b11", 0, "0"),
            ("0o17", 0, "0"),
            ("012", 0, "12"),
            ("08", 0, "8"),
            ("\u{663}", 0, "NaN"),
            ("\u{a0}7", 0, "7"),
            (long_ones.as_str(), 10, "Infinity"),
            (
                "10000000000000000000000000000000000000000000000000000000000000001",
                2,
                "18446744073709552000",
            ),
            (
                "1111111111111111111111111111111111111111111111111111111",
                2,
                "36028797018963970",
            ),
            ("77777777777777777777", 8, "1152921504606847000"),
            ("0x", 16, "NaN"),
            ("-", 0, "NaN"),
            ("  -  5", 0, "NaN"),
        ];
        for (input, radix, expected) in vectors {
            let label = format!("parseInt({:?}, {radix})", &input[..input.len().min(40)]);
            assert_js(parse_int(input, *radix), expected, &label);
        }
    }

    #[test]
    fn parse_float_matches_observed_javascript() {
        let vectors: &[(&str, &str)] = &[
            ("3.14", "3.14"),
            ("  3.14abc", "3.14"),
            ("-3.14", "-3.14"),
            ("+3.14", "3.14"),
            (".5", "0.5"),
            ("5.", "5"),
            ("-.5", "-0.5"),
            ("1e3", "1000"),
            ("1e3x", "1000"),
            ("1e", "1"),
            ("1e+", "1"),
            ("1e+5", "100000"),
            ("1.e5", "100000"),
            (".e5", "NaN"),
            ("e5", "NaN"),
            ("Infinity", "Infinity"),
            ("-Infinity", "-Infinity"),
            ("+Infinity", "Infinity"),
            ("Infinityx", "Infinity"),
            ("infinity", "NaN"),
            ("0x1F", "0"),
            ("0b1", "0"),
            ("", "NaN"),
            ("abc", "NaN"),
            ("1_0", "1"),
            ("1.5.5", "1.5"),
            ("\u{a0}5", "5"),
            ("5\u{a0}", "5"),
            ("-0", "-0"),
            ("0.0000001", "1e-7"),
            ("1e400", "Infinity"),
            ("1e-400", "0"),
            ("123456789012345678901234567890", "1.2345678901234568e+29"),
            ("--1", "NaN"),
            ("+-1", "NaN"),
            ("1e5e5", "100000"),
            ("1.2e", "1.2"),
            (".", "NaN"),
            ("-", "NaN"),
            ("00.5", "0.5"),
            ("0.5e-2xyz", "0.005"),
            ("NaN", "NaN"),
            ("\u{feff}9", "9"),
            ("\u{2028}9", "9"),
        ];
        for (input, expected) in vectors {
            assert_js(
                parse_float(input),
                expected,
                &format!("parseFloat({input:?})"),
            );
        }
    }

    #[test]
    fn to_fixed_matches_observed_javascript() {
        let vectors: &[(f64, usize, &str)] = &[
            (0.5, 0, "1"),
            (1.5, 0, "2"),
            (2.5, 0, "3"),
            (-0.5, 0, "-1"),
            (-2.5, 0, "-3"),
            (1.005, 2, "1.00"),
            (1.45, 1, "1.4"),
            (0.125, 2, "0.13"),
            (0.375, 2, "0.38"),
            (10.235, 2, "10.23"),
            (123.456, 1, "123.5"),
            (0.0, 2, "0.00"),
            (-0.0, 2, "0.00"),
            (1e21, 2, "1e+21"),
            (1.23e-10, 2, "0.00"),
            (0.000001, 7, "0.0000010"),
            (123456789.12345679, 5, "123456789.12346"),
            (0.1, 20, "0.10000000000000000555"),
            (5e-324, 3, "0.000"),
            (-1.5, 0, "-2"),
            (-0.0001, 2, "-0.00"),
            (2.345, 2, "2.35"),
            (2.5, 1, "2.5"),
            (999.995, 2, "1000.00"),
            (100000000000000000000.0, 2, "100000000000000000000.00"),
            (0.1 + 0.2, 10, "0.3000000000"),
            (1.0 / 3.0, 15, "0.333333333333333"),
            (255.0, 0, "255"),
            (0.9999, 3, "1.000"),
        ];
        for (value, digits, expected) in vectors {
            assert_eq!(
                &to_fixed(*value, *digits),
                expected,
                "({value:?}).toFixed({digits})"
            );
        }
        assert_eq!(to_fixed(f64::NAN, 2), "NaN");
        assert_eq!(to_fixed(f64::INFINITY, 2), "Infinity");
    }

    #[test]
    fn big_values_round_to_nearest_even() {
        // Above 2^64 the f64 spacing is 4096: +1 is below the halfway point, +2048 is the tie
        // (the even neighbour is 2^64), +2049 is above it.
        assert_eq!(
            parse_int("18446744073709551617", 10),
            18446744073709551616.0
        );
        assert_eq!(parse_int("0x10000000000000800", 16), 18446744073709551616.0);
        assert_eq!(parse_int("0x10000000000000801", 16), 18446744073709555712.0);
        // Below 2^64 the spacing is 2048: 2^64 - 1025 is nearer to 2^64 - 2048 than to 2^64.
        assert_eq!(
            parse_js_number("0xfffffffffffffbff"),
            18446744073709549568.0
        );
    }
}

#[cfg(test)]
mod canonical_tests {
    use super::*;

    #[test]
    fn canonical_gives_integer_form_to_integer_values() {
        assert_eq!(canonical(14.0).unwrap().to_string(), "14");
        assert_eq!(canonical(-0.0).unwrap().to_string(), "0");
        assert_eq!(canonical(0.5).unwrap().to_string(), "0.5");
        assert_eq!(
            canonical(MAX_SAFE_INTEGER).unwrap().to_string(),
            "9007199254740991"
        );
        assert!(canonical(9_007_199_254_740_992.0).unwrap().is_f64());
        assert!(canonical(f64::NAN).is_none() && canonical(f64::INFINITY).is_none());
    }
}
