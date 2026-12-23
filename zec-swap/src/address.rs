//! Zcash mainnet addresses: what is accepted, and what is sent on.
//!
//! * `t1` and `t3` (Base58Check) and `tex1` (ZIP-320) are public addresses.
//!   A `tex1` address may only be paid to: it cannot take a refund.
//! * `u1` unified addresses (ZIP-316, revision 0) are accepted when they
//!   have an Orchard receiver, and are narrowed to it. With several
//!   receivers the service would choose one, and could pay the public one
//!   without saying so; with one there is one possible payout.
//! * Sapling `zs1`, shielded-only Sapling unified addresses, revision 2
//!   addresses and testnet addresses are refused, each with its own code.
//!
//! The Orchard receiver is checked for its length only: whether its bytes
//! are a point of the curve is left to the wallet or service that pays it.

use bech32::primitives::decode::UncheckedHrpstring;
use bech32::{Bech32m, Checksum, Fe32, Hrp};
use sha2::{Digest, Sha256};

use crate::{Direction, Error};

/// The longest text read as an address or a payment link.
const MAX_INPUT: usize = 4096;
const P2PKH: [u8; 2] = [0x1C, 0xB8];
const P2SH: [u8; 2] = [0x1C, 0xBD];
const TESTNET: [[u8; 2]; 2] = [[0x1D, 0x25], [0x1C, 0xBA]];
/// Bytes of a transparent receiver.
const HASH_LEN: usize = 20;
/// Bytes of a Sapling or Orchard receiver.
const SHIELDED_LEN: usize = 43;
/// Bytes of the padding that ties a unified address to its prefix.
const PADDING_LEN: usize = 16;
/// The largest typecode or length of a unified address item.
const MAX_COMPACT: u64 = 0x0200_0000;

const TYPE_P2PKH: u64 = 0x00;
const TYPE_P2SH: u64 = 0x01;
const TYPE_SAPLING: u64 = 0x02;
const TYPE_ORCHARD: u64 = 0x03;
const TYPE_PQ: u64 = 0x04;
/// Typecodes a reader may not ignore. Revision 0 may not use them.
const MUST_UNDERSTAND: std::ops::RangeInclusive<u64> = 0xE0..=0xFC;

/// Bech32m without the 90-character limit of BIP-173, as ZIP-316 asks.
enum LongBech32m {}

impl Checksum for LongBech32m {
    type MidstateRepr = u32;
    const CODE_LENGTH: usize = MAX_INPUT;
    const CHECKSUM_LENGTH: usize = Bech32m::CHECKSUM_LENGTH;
    const GENERATOR_SH: [u32; 5] = Bech32m::GENERATOR_SH;
    const TARGET_RESIDUE: u32 = Bech32m::TARGET_RESIDUE;
}

/// Who can see a payment to the address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A `t1` or `t3` address: public.
    Transparent,
    /// A `tex1` address, used by exchanges: public.
    Exchange,
    /// The Orchard receiver of a unified address.
    Shielded,
}

impl Kind {
    /// The stable name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Kind::Transparent => "transparent",
            Kind::Exchange => "exchange",
            Kind::Shielded => "shielded",
        }
    }
}

/// An address that was accepted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    /// What kind it is.
    pub kind: Kind,
    /// As it was typed, pasted or read from a link.
    pub shown: String,
    /// What goes to the service.
    pub sent: String,
    /// Whether receivers were left out of `sent`.
    pub narrowed: bool,
}

const fn refused(code: &'static str) -> Error {
    Error::Address(code)
}

/// The address inside a `zcash:` payment link. The amount is not taken; a
/// required parameter nobody here knows refuses the whole link (ZIP-321).
fn from_link(rest: &str) -> Result<&str, Error> {
    let bad = || refused("zec_address_link");
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let mut found = (!path.is_empty()).then_some(path);
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name.starts_with("req-") || name.starts_with("address.") {
            return Err(bad());
        }
        if name == "address" && found.replace(value).is_some() {
            return Err(bad());
        }
    }
    found.filter(|address| !address.is_empty()).ok_or_else(bad)
}

/// Reads an address or a `zcash:` link.
pub fn parse(input: &str) -> Result<Address, Error> {
    let input = input.trim();
    if input.is_empty() {
        return Err(refused("zec_address_empty"));
    }
    if input.len() > MAX_INPUT {
        return Err(refused("zec_address"));
    }
    // White space, controls and look-alike or invisible characters.
    if !input.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(refused("zec_address_characters"));
    }
    let text = match input.split_once(':') {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("zcash") => from_link(rest)?,
        Some(_) => return Err(refused("zec_address")),
        None => input,
    };
    if text.starts_with('t') && !is_bech32(text) {
        return transparent(text);
    }
    let lower = text.to_ascii_lowercase();
    if !is_bech32(text) {
        return Err(refused("zec_address"));
    }
    if text != lower && text != text.to_ascii_uppercase() {
        return Err(refused("zec_address_mixed_case"));
    }
    let hrp = lower
        .rsplit_once('1')
        .map(|(hrp, _)| hrp)
        .unwrap_or_default();
    match hrp {
        "u" => unified(text, &lower),
        "tex" => exchange(text, &lower),
        "zs" => Err(refused("zec_address_sapling")),
        "zu" | "tu" => Err(refused("zec_address_revision")),
        "utest" | "textest" | "ztestsapling" | "zutest" | "tutest" | "uregtest" | "texregtest"
        | "zregtestsapling" => Err(refused("zec_address_testnet")),
        _ => Err(refused("zec_address")),
    }
}

/// As [`parse`], and refuses what cannot take a refund when ZEC is paid in.
pub fn parse_for(input: &str, direction: Direction) -> Result<Address, Error> {
    let address = parse(input)?;
    if direction == Direction::FromZec && address.kind == Kind::Exchange {
        return Err(refused("zec_address_tex_refund"));
    }
    Ok(address)
}

/// Whether `text` is a `t1` or `t3` mainnet address: the only kind a
/// deposit is accepted on.
pub fn is_deposit_address(text: &str) -> bool {
    base58_check(text).is_some_and(|(prefix, _)| prefix == P2PKH || prefix == P2SH)
}

/// Whether the text has the shape of one of the Bech32 addresses known here.
/// Base58 addresses start with `t` too, so the separator decides.
fn is_bech32(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "u1",
        "tex1",
        "zs1",
        "zu1",
        "tu1",
        "utest1",
        "textest1",
        "ztestsapling1",
        "zutest1",
        "tutest1",
        "uregtest1",
        "texregtest1",
        "zregtestsapling1",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
}

/// The version bytes and the hash of a Base58Check address.
fn base58_check(text: &str) -> Option<([u8; 2], [u8; HASH_LEN])> {
    if text.len() > 64 {
        return None;
    }
    let bytes = bs58::decode(text).into_vec().ok()?;
    let body_len = bytes.len().checked_sub(4)?;
    let (body, check) = bytes.split_at_checked(body_len)?;
    let digest = Sha256::digest(Sha256::digest(body));
    if digest.get(..4)? != check {
        return None;
    }
    let (prefix, hash) = body.split_at_checked(2)?;
    Some((prefix.try_into().ok()?, hash.try_into().ok()?))
}

fn transparent(text: &str) -> Result<Address, Error> {
    let (prefix, _) = base58_check(text).ok_or_else(|| refused("zec_address"))?;
    if TESTNET.contains(&prefix) {
        return Err(refused("zec_address_testnet"));
    }
    if prefix != P2PKH && prefix != P2SH {
        return Err(refused("zec_address"));
    }
    Ok(Address {
        kind: Kind::Transparent,
        shown: text.to_owned(),
        sent: text.to_owned(),
        narrowed: false,
    })
}

/// The bytes of a Bech32m string with a valid checksum and padding.
fn bech32m_bytes(text: &str) -> Option<Vec<u8>> {
    let parsed = UncheckedHrpstring::new(text).ok()?;
    parsed.validate_checksum::<LongBech32m>().ok()?;
    let data = parsed.data_part_ascii();
    let data = data.get(..data.len().checked_sub(LongBech32m::CHECKSUM_LENGTH)?)?;
    let mut bytes = Vec::with_capacity(data.len());
    let mut held = 0u32;
    let mut bits = 0u32;
    for &symbol in data {
        let value = Fe32::from_char(char::from(symbol)).ok()?.to_u8();
        held = ((held << 5) | u32::from(value)) & 0x0FFF;
        bits = bits.checked_add(5)?;
        if let Some(rest) = bits.checked_sub(8) {
            bits = rest;
            bytes.push(u8::try_from((held >> bits) & 0xFF).ok()?);
        }
    }
    // An incomplete group at the end: four bits at most, all zero.
    let left = held & 1u32.checked_shl(bits)?.checked_sub(1)?;
    (bits <= 4 && left == 0).then_some(bytes)
}

fn exchange(shown: &str, lower: &str) -> Result<Address, Error> {
    let hash = bech32m_bytes(lower).ok_or_else(|| refused("zec_address"))?;
    if hash.len() != HASH_LEN {
        return Err(refused("zec_address"));
    }
    Ok(Address {
        kind: Kind::Exchange,
        shown: shown.to_owned(),
        sent: lower.to_owned(),
        narrowed: false,
    })
}

/// A number of Bitcoin's compact encoding, in its shortest form.
fn compact_size(bytes: &[u8]) -> Option<(u64, &[u8])> {
    let (&first, rest) = bytes.split_first()?;
    let (width, least) = match first {
        0xFD => (2, 0xFD),
        0xFE => (4, 0x1_0000),
        0xFF => (8, 0x1_0000_0000),
        small => return Some((u64::from(small), rest)),
    };
    let (number, rest) = rest.split_at_checked(width)?;
    let mut wide = [0u8; 8];
    wide.get_mut(..width)?.copy_from_slice(number);
    let value = u64::from_le_bytes(wide);
    (value >= least).then_some((value, rest))
}

/// One part of a unified address.
type Item = (u64, Vec<u8>);

fn padding(hrp: &str) -> [u8; PADDING_LEN] {
    let mut padding = [0u8; PADDING_LEN];
    for (slot, byte) in padding.iter_mut().zip(hrp.bytes()) {
        *slot = byte;
    }
    padding
}

/// The items of a `u1` address in lower case, checked against ZIP-316.
fn items(address: &str) -> Result<Vec<Item>, Error> {
    let bad = || refused("zec_address");
    let jumbled = bech32m_bytes(address).ok_or_else(bad)?;
    let plain = f4jumble::f4jumble_inv(&jumbled).map_err(|_| bad())?;
    let end = plain.len().checked_sub(PADDING_LEN).ok_or_else(bad)?;
    let (mut rest, tail) = plain.split_at_checked(end).ok_or_else(bad)?;
    if tail != padding("u") {
        return Err(bad());
    }
    let mut items: Vec<Item> = Vec::new();
    while !rest.is_empty() {
        let (typecode, after) = compact_size(rest).ok_or_else(bad)?;
        let (length, after) = compact_size(after).ok_or_else(bad)?;
        if typecode > MAX_COMPACT || length > MAX_COMPACT {
            return Err(bad());
        }
        let length = usize::try_from(length).map_err(|_| bad())?;
        let (data, after) = after.split_at_checked(length).ok_or_else(bad)?;
        // Ascending typecodes, so none appears twice.
        if items.last().is_some_and(|(last, _)| *last >= typecode) {
            return Err(bad());
        }
        let expected = match typecode {
            TYPE_P2PKH | TYPE_P2SH => Some(HASH_LEN),
            TYPE_SAPLING | TYPE_ORCHARD => Some(SHIELDED_LEN),
            TYPE_PQ => Some(33),
            _ => None,
        };
        if MUST_UNDERSTAND.contains(&typecode)
            || expected.is_some_and(|expected| expected != data.len())
        {
            return Err(bad());
        }
        items.push((typecode, data.to_vec()));
        rest = after;
    }
    let has = |wanted: u64| items.iter().any(|(typecode, _)| *typecode == wanted);
    if (has(TYPE_P2PKH) && has(TYPE_P2SH))
        || (has(TYPE_PQ) && (has(TYPE_P2PKH) || has(TYPE_P2SH) || has(TYPE_SAPLING)))
        || !(has(TYPE_SAPLING) || has(TYPE_ORCHARD))
    {
        return Err(bad());
    }
    Ok(items)
}

/// A unified address holding the Orchard receiver alone.
fn orchard_alone(receiver: &[u8]) -> Option<String> {
    let mut plain = vec![
        u8::try_from(TYPE_ORCHARD).ok()?,
        u8::try_from(receiver.len()).ok()?,
    ];
    plain.extend_from_slice(receiver);
    plain.extend_from_slice(&padding("u"));
    let jumbled = f4jumble::f4jumble(&plain).ok()?;
    bech32::encode_lower::<LongBech32m>(Hrp::parse("u").ok()?, &jumbled).ok()
}

fn unified(shown: &str, lower: &str) -> Result<Address, Error> {
    let found = items(lower)?;
    let (_, receiver) = found
        .iter()
        .find(|(typecode, _)| *typecode == TYPE_ORCHARD)
        .ok_or_else(|| refused("zec_address_no_orchard"))?;
    let sent = orchard_alone(receiver).ok_or_else(|| refused("zec_address"))?;
    // Read back what will be sent: it must hold those bytes and no other.
    if items(&sent)? != [(TYPE_ORCHARD, receiver.clone())] {
        return Err(refused("zec_address"));
    }
    Ok(Address {
        kind: Kind::Shielded,
        shown: shown.to_owned(),
        sent,
        narrowed: found.len() > 1,
    })
}

#[cfg(test)]
mod tests;
