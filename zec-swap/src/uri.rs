//! The `zcash:` payment link behind a QR code (ZIP-321).

use crate::address::is_deposit_address;
use crate::amount::{format, ZEC_DECIMALS, ZEC_MAX_ZATOSHI};
use crate::Error;

/// `zcash:<t address>?amount=<decimal>`. Only the kind of address the
/// service gives for a deposit is written, and only a payable amount.
pub fn payment_uri(address: &str, zatoshi: u128) -> Result<String, Error> {
    if !is_deposit_address(address) {
        return Err(Error::Address("zec_address"));
    }
    if zatoshi == 0 || zatoshi > ZEC_MAX_ZATOSHI {
        return Err(Error::Amount("zec_amount"));
    }
    Ok(format!(
        "zcash:{address}?amount={}",
        format(zatoshi, ZEC_DECIMALS)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const T1: &str = "t1V9mnyk5Z5cTNMCkLbaDwSskgJZucTLdgW";

    #[test]
    fn writes_the_shortest_amount_with_a_dot() {
        assert_eq!(
            payment_uri(T1, 20_000_000).unwrap(),
            format!("zcash:{T1}?amount=0.2")
        );
        assert_eq!(
            payment_uri(T1, 1).unwrap(),
            format!("zcash:{T1}?amount=0.00000001")
        );
        assert_eq!(
            payment_uri(T1, 100_000_000).unwrap(),
            format!("zcash:{T1}?amount=1")
        );
    }

    #[test]
    fn refuses_other_addresses_and_amounts() {
        assert!(payment_uri("tex10wur2u9clts5dcpu2vc6qg93uzyj7cca2xm732", 1).is_err());
        assert!(payment_uri("t1V9mnyk5Z5cTNMCkLbaDwSskgJZucTLdgX", 1).is_err());
        assert!(payment_uri(T1, 0).is_err());
        assert!(payment_uri(T1, ZEC_MAX_ZATOSHI + 1).is_err());
    }
}
