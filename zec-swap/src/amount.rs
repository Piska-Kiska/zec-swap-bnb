//! Amounts as text and as whole numbers of the smallest unit. No float is
//! used anywhere.

use crate::Error;

/// Decimal places of ZEC: one ZEC is 100,000,000 zatoshi.
pub const ZEC_DECIMALS: u8 = 8;
/// The most ZEC there can ever be, in zatoshi.
pub const ZEC_MAX_ZATOSHI: u128 = 21_000_000 * 100_000_000;
/// The longest text read as an amount.
const MAX_CHARS: usize = 60;

fn scale(decimals: u8) -> Option<u128> {
    10u128.checked_pow(u32::from(decimals))
}

/// Reads what a person typed: digits and at most one dot, with no more
/// places than the coin has. A comma, a sign, an exponent or a separator of
/// thousands is refused.
pub fn parse(text: &str, decimals: u8) -> Result<u128, Error> {
    let text = text.trim();
    if text.is_empty() || text.len() > MAX_CHARS {
        return Err(Error::Amount("zec_amount"));
    }
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(whole) || !digits(fraction) || (whole.is_empty() && fraction.is_empty()) {
        return Err(Error::Amount("zec_amount"));
    }
    if fraction.len() > usize::from(decimals) {
        return Err(Error::Amount("zec_amount_places"));
    }
    let large = || Error::Amount("zec_amount_large");
    let read = |part: &str| -> Result<u128, Error> {
        if part.is_empty() {
            Ok(0)
        } else {
            part.parse().map_err(|_| large())
        }
    };
    let missing =
        u8::try_from(usize::from(decimals).saturating_sub(fraction.len())).map_err(|_| large())?;
    let whole = read(whole)?
        .checked_mul(scale(decimals).ok_or_else(large)?)
        .ok_or_else(large)?;
    let fraction = read(fraction)?
        .checked_mul(scale(missing).ok_or_else(large)?)
        .ok_or_else(large)?;
    whole.checked_add(fraction).ok_or_else(large)
}

/// Writes smallest units with a decimal point and no trailing zeros:
/// `150000000` with eight places is `1.5`. A scale too large to hold, which
/// no coin has, leaves the number as it is.
pub fn format(units: u128, decimals: u8) -> String {
    let Some(scale) = scale(decimals) else {
        return units.to_string();
    };
    let whole = units.checked_div(scale).unwrap_or(units);
    let fraction = units.checked_rem(scale).unwrap_or(0);
    let digits = format!("{fraction:0>width$}", width = usize::from(decimals));
    let digits = digits.trim_end_matches('0');
    if digits.is_empty() {
        whole.to_string()
    } else {
        format!("{whole}.{digits}")
    }
}

/// A whole number of smallest units as the service writes it: digits only.
pub(crate) fn whole(text: &str) -> Option<u128> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_people_type() {
        assert_eq!(parse("1", 8), Ok(100_000_000));
        assert_eq!(parse(" 0.25 ", 8), Ok(25_000_000));
        assert_eq!(parse(".5", 8), Ok(50_000_000));
        assert_eq!(parse("5.", 8), Ok(500_000_000));
        assert_eq!(parse("0.000000000000000001", 18), Ok(1));
        assert_eq!(parse("0", 8), Ok(0));
    }

    #[test]
    fn refuses_everything_else() {
        for bad in [
            "", " ", ".", "-1", "+1", "1,5", "1.2.3", "1e8", "0x10", "1 000", "١",
        ] {
            assert_eq!(parse(bad, 8), Err(Error::Amount("zec_amount")), "{bad}");
        }
        assert_eq!(
            parse("0.000000001", 8),
            Err(Error::Amount("zec_amount_places"))
        );
        assert_eq!(
            parse("999999999999999999999999999999999999999", 18),
            Err(Error::Amount("zec_amount_large"))
        );
        assert_eq!(parse(&"1".repeat(61), 0), Err(Error::Amount("zec_amount")));
        for bad in ["", "-1", "1.0", " 1"] {
            assert_eq!(whole(bad), None, "{bad}");
        }
    }

    #[test]
    fn writing_and_reading_agree() {
        // A fixed multiplicative walk over the range, small and large.
        let mut value = 1u128;
        for step in 0..4_000u128 {
            value = (value
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(step))
                % 1_000_000_000_000_000_000_000_000_000;
            for decimals in [0u8, 6, 8, 18] {
                for units in [value, value % 1_000, value - value % 100_000_000] {
                    let text = format(units, decimals);
                    assert_eq!(parse(&text, decimals), Ok(units), "{text} {decimals}");
                    assert!(!text.contains('.') || !text.ends_with('0'));
                }
            }
        }
    }
}
