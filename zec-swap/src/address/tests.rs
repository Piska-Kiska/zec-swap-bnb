use super::*;
use serde_json::Value;

const UNIFIED: &str = include_str!("../../tests/vectors/unified_address.json");
const TEX: &str = include_str!("../../tests/vectors/zip_0320.json");
const JUMBLE: &str = include_str!("../../tests/vectors/f4jumble.json");

/// Test addresses of the official vectors (t1, tex) and of ZIP-214 (t3).
const T1: &str = "t1V9mnyk5Z5cTNMCkLbaDwSskgJZucTLdgW";
const T3: &str = "t3LmX1cxWPPPqL4TZHx42HU3U5ghbFjRiif";

/// The data rows of a vector file, after its two header lines.
fn rows(text: &str) -> Vec<Vec<Value>> {
    let all: Vec<Vec<Value>> = serde_json::from_str(text).unwrap();
    all.into_iter().skip(2).collect()
}

fn hex(value: &Value) -> Option<Vec<u8>> {
    let text = value.as_str()?;
    Some(
        (0..text.len() / 2)
            .map(|at| u8::from_str_radix(&text[at * 2..at * 2 + 2], 16).unwrap())
            .collect(),
    )
}

fn code(input: &str) -> &'static str {
    match parse(input) {
        Ok(_) => "accepted",
        Err(error) => error.code(),
    }
}

/// A `u1` address made of the given raw items.
fn made(hrp: &str, items: &[(u8, Vec<u8>)]) -> String {
    let mut plain = Vec::new();
    for (typecode, data) in items {
        plain.push(*typecode);
        plain.push(u8::try_from(data.len()).unwrap());
        plain.extend_from_slice(data);
    }
    plain.extend_from_slice(&padding(hrp));
    let jumbled = f4jumble::f4jumble(&plain).unwrap();
    bech32::encode_lower::<LongBech32m>(Hrp::parse(hrp).unwrap(), &jumbled).unwrap()
}

fn orchard() -> (u8, Vec<u8>) {
    (3, vec![7; 43])
}

#[test]
fn f4jumble_matches_the_official_vectors() {
    for row in rows(JUMBLE) {
        let normal = hex(&row[0]).unwrap();
        let jumbled = hex(&row[1]).unwrap();
        // The longest vectors only exercise the library's own limits.
        if normal.len() > 4096 {
            continue;
        }
        assert_eq!(f4jumble::f4jumble(&normal).unwrap(), jumbled);
        assert_eq!(f4jumble::f4jumble_inv(&jumbled).unwrap(), normal);
    }
}

#[test]
fn unified_vectors_are_read_and_narrowed_to_orchard() {
    let (mut with, mut without) = (0, 0);
    for row in rows(UNIFIED) {
        let text = row[6].as_str().unwrap();
        let expected: Vec<(u64, Vec<u8>)> = {
            let mut list = Vec::new();
            if let Some(data) = hex(&row[0]) {
                list.push((0, data));
            }
            if let Some(data) = hex(&row[1]) {
                list.push((1, data));
            }
            if let Some(data) = hex(&row[2]) {
                list.push((2, data));
            }
            if let Some(data) = hex(&row[3]) {
                list.push((3, data));
            }
            if let (Some(typecode), Some(data)) = (row[4].as_u64(), hex(&row[5])) {
                list.push((typecode, data));
            }
            list
        };
        assert_eq!(items(text).unwrap(), expected, "{text}");
        match hex(&row[3]) {
            Some(receiver) => {
                with += 1;
                let address = parse(text).unwrap();
                assert_eq!(address.kind, Kind::Shielded);
                assert_eq!(address.shown, text);
                assert_eq!(address.narrowed, expected.len() > 1);
                assert_eq!(items(&address.sent).unwrap(), [(3, receiver.clone())]);
                assert_eq!(Some(address.sent.clone()), orchard_alone(&receiver));
                if !address.narrowed {
                    assert_eq!(address.sent, text);
                }
                // Narrowing what is already narrow changes nothing.
                let again = parse(&address.sent).unwrap();
                assert_eq!((again.sent, again.narrowed), (address.sent, false));
                // The all-capitals form of a QR code is the same address.
                let capitals = parse(&text.to_ascii_uppercase()).unwrap();
                assert_eq!(capitals.sent, parse(text).unwrap().sent);
            }
            None => {
                without += 1;
                assert_eq!(code(text), "zec_address_no_orchard", "{text}");
            }
        }
    }
    assert!(with > 30 && without > 5, "{with} {without}");
}

#[test]
fn tex_vectors_are_accepted_for_a_payout_only() {
    for row in rows(TEX) {
        let t = row[0].as_str().unwrap();
        let hash = hex(&row[1]).unwrap();
        let tex = row[2].as_str().unwrap();
        assert_eq!(parse(t).unwrap().kind, Kind::Transparent);
        assert_eq!(base58_check(t).unwrap().1.to_vec(), hash);
        let address = parse_for(tex, Direction::ToZec).unwrap();
        assert_eq!((address.kind, address.sent.as_str()), (Kind::Exchange, tex));
        assert_eq!(bech32m_bytes(tex).unwrap(), hash);
        assert_eq!(
            parse_for(tex, Direction::FromZec),
            Err(Error::Address("zec_address_tex_refund"))
        );
    }
}

#[test]
fn transparent_addresses() {
    for good in [T1, T3] {
        let address = parse(&format!("  {good}\n")).unwrap();
        assert_eq!(address.kind, Kind::Transparent);
        assert_eq!(
            (address.shown.as_str(), address.sent.as_str()),
            (good, good)
        );
        assert!(is_deposit_address(good));
    }
    assert_eq!(code("t1V9mnyk5Z5cTNMCkLbaDwSskgJZucTLdgX"), "zec_address");
    assert_eq!(code(&T1[..34]), "zec_address");
    let encode = |prefix: [u8; 2], len: usize| {
        let mut body = prefix.to_vec();
        body.resize(2 + len, 1);
        let digest = Sha256::digest(Sha256::digest(&body));
        body.extend_from_slice(&digest[..4]);
        bs58::encode(body).into_string()
    };
    for prefix in TESTNET {
        let text = encode(prefix, 20);
        assert!(text.starts_with('t'), "{text}");
        assert_eq!(code(&text), "zec_address_testnet", "{text}");
        assert!(!is_deposit_address(&text));
    }
    assert_eq!(code(&encode(P2PKH, 19)), "zec_address");
    assert_eq!(code(&encode(P2PKH, 21)), "zec_address");
}

#[test]
fn every_refusal_has_its_code() {
    assert_eq!(code(""), "zec_address_empty");
    assert_eq!(code("   "), "zec_address_empty");
    assert_eq!(code("hello"), "zec_address");
    assert_eq!(
        code("0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed"),
        "zec_address"
    );
    assert_eq!(code("bitcoin:abc"), "zec_address");
    for inside in [" ", "\u{200b}", "\u{a0}", "\n", "\u{202e}"] {
        let broken = format!("{}{inside}{}", &T1[..10], &T1[10..]);
        assert_eq!(code(&broken), "zec_address_characters", "{inside:?}");
    }
    assert_eq!(
        code("zs1nahqh7g2rr7qhxur460j8t2rtpjgvwzg9dw7lzt4vddkdlv2wzpnt7frtgccdmq0qvlcgarqada"),
        "zec_address_sapling"
    );
    assert_eq!(code("zu1qqqqqqqq"), "zec_address_revision");
    assert_eq!(code("tu1qqqqqqqq"), "zec_address_revision");
    for testnet in ["utest1qqqq", "ztestsapling1qqqq", "textest1qqqq"] {
        assert_eq!(code(testnet), "zec_address_testnet");
    }
    let tex = "tex10wur2u9clts5dcpu2vc6qg93uzyj7cca2xm732";
    assert_eq!(code(&tex.to_ascii_uppercase()), "accepted");
    assert_eq!(
        code("Tex10wur2u9clts5dcpu2vc6qg93uzyj7cca2xm732"),
        "zec_address_mixed_case"
    );
    assert_eq!(
        code("tex10wur2u9clts5dcpu2vc6qg93uzyj7cca2xm733"),
        "zec_address"
    );
    let narrow = made("u", &[orchard()]);
    let mixed = format!("U{}", &narrow[1..]);
    assert_eq!(code(&mixed), "zec_address_mixed_case");
    // Bech32 instead of Bech32m.
    let jumbled = bech32m_bytes(&narrow).unwrap();
    let old = bech32::encode_lower::<bech32::Bech32>(Hrp::parse("u").unwrap(), &jumbled).unwrap();
    assert_eq!(code(&old), "zec_address");
    assert_eq!(code(&format!("u1{}", "q".repeat(MAX_INPUT))), "zec_address");
}

#[test]
fn a_single_changed_character_is_refused() {
    let address = made("u", &[(0, vec![1; 20]), orchard()]);
    for at in 2..address.len() {
        let mut bytes = address.clone().into_bytes();
        bytes[at] = if bytes[at] == b'q' { b'p' } else { b'q' };
        assert!(
            parse(&String::from_utf8(bytes).unwrap()).is_err(),
            "at {at}"
        );
    }
}

#[test]
fn unified_rules_of_the_zip() {
    let t = (0u8, vec![1; 20]);
    let script = (1u8, vec![2; 20]);
    let sapling = (2u8, vec![3; 43]);
    let unknown = (0x20u8, vec![4; 5]);
    let good = made(
        "u",
        &[t.clone(), sapling.clone(), orchard(), unknown.clone()],
    );
    let parsed = parse(&good).unwrap();
    assert!(parsed.narrowed);
    assert_eq!(parsed.sent, made("u", &[orchard()]));
    for (name, list) in [
        ("duplicate", vec![orchard(), orchard()]),
        ("order", vec![orchard(), sapling.clone()]),
        (
            "both transparent",
            vec![t.clone(), script.clone(), orchard()],
        ),
        ("no shielded", vec![t.clone(), unknown.clone()]),
        ("must understand", vec![orchard(), (0xE0, vec![0; 4])]),
        ("short orchard", vec![(3, vec![7; 42])]),
        ("short hash", vec![(0, vec![1; 19]), orchard()]),
        ("pq with sapling", vec![sapling.clone(), (4, vec![5; 33])]),
    ] {
        assert_eq!(code(&made("u", &list)), "zec_address", "{name}");
    }
    assert_eq!(code(&made("u", &[t, sapling])), "zec_address_no_orchard");
}

#[test]
fn broken_framing_and_padding_are_refused() {
    let jumbled = |plain: &[u8]| {
        let jumbled = f4jumble::f4jumble(plain).unwrap();
        bech32::encode_lower::<LongBech32m>(Hrp::parse("u").unwrap(), &jumbled).unwrap()
    };
    let mut plain = vec![3, 43];
    plain.extend_from_slice(&[7; 43]);
    // Another prefix's padding.
    let mut other = plain.clone();
    other.extend_from_slice(&padding("utest"));
    assert_eq!(code(&jumbled(&other)), "zec_address");
    // A length that runs past the end.
    let mut long = vec![3, 44];
    long.extend_from_slice(&[7; 43]);
    long.extend_from_slice(&padding("u"));
    assert_eq!(code(&jumbled(&long)), "zec_address");
    // A typecode written longer than it has to be.
    let mut wide = vec![0xFD, 3, 0];
    wide.extend_from_slice(&plain[1..]);
    wide.extend_from_slice(&padding("u"));
    assert_eq!(code(&jumbled(&wide)), "zec_address");
}

#[test]
fn payment_links_give_their_address_only() {
    for link in [
        format!("zcash:{T1}"),
        format!("ZCASH:{T1}?amount=1.5&memo=abc&label=x"),
        format!("zcash:?address={T1}&amount=2"),
    ] {
        assert_eq!(parse(&link).unwrap().sent, T1, "{link}");
    }
    for link in [
        "zcash:".to_owned(),
        "zcash:?amount=1".to_owned(),
        format!("zcash:{T1}?req-anything=1"),
        format!("zcash:{T1}?address={T3}"),
        format!("zcash:?address={T1}&address.1={T3}"),
    ] {
        assert_eq!(code(&link), "zec_address_link", "{link}");
    }
}
