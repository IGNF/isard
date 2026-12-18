//! Domain · geodesy — a coordinate written as text, for a person (`french`: `652 000`, `48,856614`) or to be pasted
//! elsewhere (`plain`: `652000`, `48.856614`). Read by the coordinates control (`isard-widgets`) and the CRS grids'
//! labels (`isard-layers`), so that both write a number the same way.
//!
//! Written from integers, not with Rust's float formatting, which would add some 10 KB to the WebAssembly modules that
//! use it.

/// A finite coordinate rounded to `decimals`: its sign, then its digits as one integer (`-12.345` to 2 decimals:
/// negative, 1235). Exact while that integer is under 2⁶⁴ (a coordinate of 10⁷ metres, up to 12 decimals)
fn rounded(value: f64, decimals: u32) -> (bool, u64) {
    let scale = 10f64.powi(decimals as i32);

    (value.is_sign_negative(), (value.abs() * scale).round() as u64)
}

/// The decimal digits of `number`, most significant first
fn digits(number: u64) -> Vec<u8> {
    let mut digits = Vec::new();
    let mut rest = number;

    loop {
        digits.push(b'0' + (rest % 10) as u8);
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    digits.reverse();

    digits
}

/// Writes `value` with `decimals` decimals, its thousands separated by `thousands` (none if `None`), its decimals
/// after `decimal_mark`
fn write(value: f64, decimals: u32, thousands: Option<char>, decimal_mark: char) -> String {
    let (negative, scaled) = rounded(value, decimals);
    // Zeros in front so that a number under 1 still has its whole part (0.05 to 2 decimals: `005`, written `0,05`)
    let mut all = digits(scaled);
    let fraction_length = decimals as usize;

    while all.len() <= fraction_length {
        all.insert(0, b'0');
    }

    let whole_length = all.len() - fraction_length;
    let mut text = String::from(if negative { "-" } else { "" });

    for (i, &digit) in all[..whole_length].iter().enumerate() {
        if let Some(separator) = thousands
            && i > 0
            && (whole_length - i).is_multiple_of(3)
        {
            text.push(separator);
        }
        text.push(char::from(digit));
    }
    if fraction_length > 0 {
        text.push(decimal_mark);
        text.extend(all[whole_length..].iter().map(|&digit| char::from(digit)));
    }

    text
}

/// A coordinate as French writes it, with exactly `decimals` decimals: its thousands apart by a narrow no-break space
/// (U+202F), a decimal comma (`1 234 567`, `-2 000,50`). The same text as JavaScript's
/// `toLocaleString('fr-FR', { minimumFractionDigits: decimals, maximumFractionDigits: decimals })` for a finite value,
/// except at an exact tie of its shortest decimal writing (`1.005` to 2 decimals: `1,00` here, as the binary value is
/// just under; `1,01` there)
#[must_use]
pub fn french(value: f64, decimals: u32) -> String {
    write(value, decimals, Some('\u{202f}'), ',')
}

/// A coordinate with exactly `decimals` decimals, a decimal point and nothing between its thousands (`1234567.50`): the
/// same text as JavaScript's `toFixed(decimals)` for a finite value
#[must_use]
pub fn plain(value: f64, decimals: u32) -> String {
    write(value, decimals, None, '.')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn french_separates_thousands_and_writes_a_comma() {
        assert_eq!(french(1_234_567.0, 0), "1\u{202f}234\u{202f}567");
        assert_eq!(french(-2000.5, 2), "-2\u{202f}000,50");
        assert_eq!(french(652.0, 0), "652");
        assert_eq!(french(1234.0, 0), "1\u{202f}234");
        assert_eq!(french(0.05, 2), "0,05");
        assert_eq!(french(2.352_221_9, 6), "2,352222");
        assert_eq!(french(-0.0001, 0), "-0");
    }

    #[test]
    fn plain_writes_as_to_fixed() {
        assert_eq!(plain(652_000.4, 0), "652000");
        assert_eq!(plain(48.856_614, 6), "48.856614");
        assert_eq!(plain(-1234.5, 1), "-1234.5");
        assert_eq!(plain(0.5, 0), "1");
    }
}
