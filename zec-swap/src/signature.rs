//! The signature of a 1Click quote.
//!
//! The service signs every quote it gives with one Ed25519 key it
//! publishes. What is signed is the Base58 text of the SHA-256 hash of the
//! quote's canonical JSON: the request fields the service echoes, the
//! amounts of the quote (and, for an order, the deposit address and its
//! times) and the reply's time stamp, with the keys in sorted order and no
//! spaces. A reply that was changed on the way, or that the service did
//! not make, does not verify.
//!
//! The key, the signed fields and the hashing steps are those of
//! `verifyQuoteSignature` in NEAR's `one-click-sdk-typescript` (ISC,
//! Copyright (c) 2025, NEAR Foundation; see `LICENSE-ONE-CLICK-SDK`), and
//! signed answers of the service are kept as test fixtures. If the service
//! rotates the key or adds a signed field, every quote is refused until the
//! change is carried here.
//!
//! For an order the quote's own deadline is signed in place of the echoed
//! one, so the echoed deadline is not covered.
//!
//! The echoed `appFees` are not part of what is signed, which is why the
//! fee is also held under fixed caps by [`crate::quote`].

use std::collections::BTreeMap;

use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// The service's published signing key (Base58 of the 32-byte public key).
pub const MANAGER_KEY: &str = "reYaWhvwu8Jzo3WUM3zhn6VrhuMEF4eADL17qtRVifc";

const PREFIX: &str = "ed25519:";

/// Request fields taken as they come.
const REQUEST_PLAIN: [&str; 12] = [
    "dry",
    "swapType",
    "slippageTolerance",
    "originAsset",
    "depositType",
    "destinationAsset",
    "amount",
    "refundTo",
    "refundType",
    "recipient",
    "recipientType",
    "deadline",
];
/// Request fields that count only when they are set (not empty, zero or false).
const REQUEST_SET: [&str; 5] = [
    "quoteWaitingTimeMs",
    "referral",
    "virtualChainRecipient",
    "virtualChainRefundRecipient",
    "customRecipientMsg",
];
/// Quote fields every signed quote has.
const QUOTE_PLAIN: [&str; 8] = [
    "amountIn",
    "amountInFormatted",
    "amountInUsd",
    "minAmountIn",
    "amountOut",
    "amountOutFormatted",
    "amountOutUsd",
    "minAmountOut",
];
/// Quote fields of an order (not of a price only), when they are set.
const QUOTE_SET: [&str; 7] = [
    "depositAddress",
    "depositMemo",
    "deadline",
    "timeWhenInactive",
    "timeEstimate",
    "refundFee",
    "withdrawFee",
];

/// Whether a JSON value counts as set: not null, false, zero or empty text.
fn is_set(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|figure| figure != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// The text that is hashed and signed, or `None` when the reply does not
/// have the shape of a quote.
fn signed_text(reply: &Value) -> Option<String> {
    let root = reply.as_object()?;
    let request = root.get("quoteRequest")?.as_object()?;
    let quote = root.get("quote")?.as_object()?;
    let stamp = root.get("timestamp")?.as_str()?;
    let dry = request.get("dry")?.as_bool()?;
    let mut fields: BTreeMap<&str, Value> = BTreeMap::new();
    for key in REQUEST_PLAIN {
        if let Some(value) = request.get(key) {
            fields.insert(key, value.clone());
        }
    }
    for key in REQUEST_SET {
        if let Some(value) = request.get(key).filter(|value| is_set(value)) {
            fields.insert(key, value.clone());
        }
    }
    for key in QUOTE_PLAIN {
        if let Some(value) = quote.get(key) {
            fields.insert(key, value.clone());
        }
    }
    if !dry {
        for key in QUOTE_SET {
            match quote.get(key).filter(|value| is_set(value)) {
                Some(value) => {
                    fields.insert(key, value.clone());
                }
                // The quote's own time replaces the request's, even when
                // it is empty.
                None => {
                    fields.remove(key);
                }
            }
        }
    }
    fields.insert("timestamp", Value::String(stamp.to_owned()));
    serde_json::to_string(&fields).ok()
}

fn key_bytes(text: &str) -> Option<Vec<u8>> {
    bs58::decode(text.strip_prefix(PREFIX).unwrap_or(text))
        .into_vec()
        .ok()
}

/// Whether `reply` (a quote answer as JSON) carries a valid signature of
/// the service whose public key is `key` (Base58, as published).
pub fn verifies(reply: &Value, key: &str) -> bool {
    let Some(text) = signed_text(reply) else {
        return false;
    };
    let Some(signature) = reply.get("signature").and_then(Value::as_str) else {
        return false;
    };
    let (Some(signature), Some(key)) = (key_bytes(signature), key_bytes(key)) else {
        return false;
    };
    let (Ok(signature), Ok(key)) = (
        Signature::from_slice(&signature),
        <[u8; 32]>::try_from(key.as_slice())
            .map_err(|_| ())
            .and_then(|bytes| VerifyingKey::from_bytes(&bytes).map_err(|_| ())),
    ) else {
        return false;
    };
    let hash = bs58::encode(Sha256::digest(text.as_bytes())).into_string();
    key.verify(hash.as_bytes(), &signature).is_ok()
}

/// A key of the tests' own, and a way to sign with it.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn signer() -> SigningKey {
        SigningKey::from_bytes(&[9; 32])
    }

    /// The public key (Base58) that [`sign`] signs for.
    pub(crate) fn public() -> String {
        bs58::encode(signer().verifying_key().to_bytes()).into_string()
    }

    /// Puts a valid signature of the tests' key on `reply`.
    pub(crate) fn sign(reply: &mut Value) {
        let Some(text) = signed_text(reply) else {
            return;
        };
        let hash = bs58::encode(Sha256::digest(text.as_bytes())).into_string();
        let signature = signer().sign(hash.as_bytes());
        reply["signature"] = Value::String(format!(
            "{PREFIX}{}",
            bs58::encode(signature.to_bytes()).into_string()
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Price-only answers the service gave on 2026-12-23, asked with
    /// published test addresses.
    const ANSWERS: [&str; 2] = [
        include_str!("../tests/fixtures/dry_to_zec.json"),
        include_str!("../tests/fixtures/dry_from_zec.json"),
    ];

    #[test]
    fn the_services_own_answers_verify() {
        for body in ANSWERS {
            let reply: Value = serde_json::from_str(body).unwrap();
            assert!(verifies(&reply, MANAGER_KEY));
        }
    }

    #[test]
    fn every_changed_signed_field_is_refused() {
        for body in ANSWERS {
            let reply: Value = serde_json::from_str(body).unwrap();
            let changed = |part: &str, key: &str| {
                let mut other = reply.clone();
                other[part][key] = match &reply[part][key] {
                    Value::Number(_) => json!(1_234_567),
                    Value::Bool(flag) => json!(!flag),
                    _ => json!("1234567"),
                };
                other
            };
            for key in REQUEST_PLAIN {
                assert!(
                    !verifies(&changed("quoteRequest", key), MANAGER_KEY),
                    "{key}"
                );
            }
            for key in QUOTE_PLAIN {
                assert!(!verifies(&changed("quote", key), MANAGER_KEY), "{key}");
            }
            let mut other = reply.clone();
            other["timestamp"] = json!("2026-01-01T00:00:00.000Z");
            assert!(!verifies(&other, MANAGER_KEY));
        }
    }

    #[test]
    fn every_field_of_an_order_is_signed() {
        let mut order: Value = serde_json::from_str(ANSWERS[1]).unwrap();
        order["quoteRequest"]["dry"] = json!(false);
        for key in QUOTE_SET {
            order["quote"][key] = json!(format!("value of {key}"));
        }
        testing::sign(&mut order);
        assert!(verifies(&order, &testing::public()));
        for key in QUOTE_SET {
            let mut other = order.clone();
            other["quote"][key] = json!("changed");
            assert!(!verifies(&other, &testing::public()), "{key}");
        }
    }

    #[test]
    fn another_key_or_a_broken_signature_does_not_verify() {
        let reply: Value = serde_json::from_str(ANSWERS[0]).unwrap();
        assert!(!verifies(&reply, &testing::public()));
        assert!(!verifies(&reply, "not a key"));
        let mut broken = reply.clone();
        broken["signature"] = json!("ed25519:abc");
        assert!(!verifies(&broken, MANAGER_KEY));
        let mut missing = reply;
        missing.as_object_mut().unwrap().remove("signature");
        assert!(!verifies(&missing, MANAGER_KEY));
        assert!(!verifies(&json!({}), MANAGER_KEY));
        assert!(!verifies(&json!([]), MANAGER_KEY));
    }

    #[test]
    fn unset_values_are_left_out_like_the_service_does() {
        assert!(!is_set(&json!(0)));
        assert!(!is_set(&json!("")));
        assert!(!is_set(&Value::Null));
        assert!(!is_set(&json!(false)));
        assert!(is_set(&json!(44)));
        assert!(is_set(&json!("0x1")));
    }
}
