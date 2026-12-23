//! The addresses of the Ethereum family, which BNB Chain is one of.

use sha3::{Digest, Keccak256};

/// Whether `text` is `0x` and forty hex digits. A mix of small and capital
/// letters is a checksum (EIP-55) and has to be right.
pub(crate) fn is_address(text: &str) -> bool {
    let Some(body) = text.strip_prefix("0x") else {
        return false;
    };
    if body.len() != 40 || !body.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return false;
    }
    let small = body.bytes().any(|byte| byte.is_ascii_lowercase());
    let capital = body.bytes().any(|byte| byte.is_ascii_uppercase());
    if !(small && capital) {
        return true;
    }
    let plain = body.to_ascii_lowercase();
    let digest = Keccak256::digest(plain.as_bytes());
    let nibbles = digest.iter().flat_map(|byte| [byte >> 4, byte & 15]);
    body.bytes()
        .zip(plain.bytes())
        .zip(nibbles)
        .all(|((given, low), mark)| {
            let expected = if mark >= 8 {
                low.to_ascii_uppercase()
            } else {
                low
            };
            given == expected
        })
}

/// Whether `text` is the all-zero address, to which a payment is lost.
pub(crate) fn is_zero(text: &str) -> bool {
    text.strip_prefix("0x")
        .is_some_and(|body| body.bytes().all(|byte| byte == b'0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksummed_and_single_case_addresses_pass() {
        // The examples of EIP-55.
        for good in [
            "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed",
            "0xfB6916095ca1df60bB79Ce92cE3Ea74c37c5d359",
            "0x5aaeb6053f3e94c9b9a09f33669435e7ef1beaed",
            "0x5AAEB6053F3E94C9B9A09F33669435E7EF1BEAED",
        ] {
            assert!(is_address(good), "{good}");
        }
        for bad in [
            "0x5AAeb6053F3E94C9b9A09f33669435E7Ef1BeAed",
            "5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed",
            "0x5aaeb6053f3e94c9b9a09f33669435e7ef1beae",
            "0x5aaeb6053f3e94c9b9a09f33669435e7ef1beaeg",
            "",
        ] {
            assert!(!is_address(bad), "{bad}");
        }
        assert!(is_zero("0x0000000000000000000000000000000000000000"));
        assert!(!is_zero("0x0000000000000000000000000000000000000001"));
    }
}
