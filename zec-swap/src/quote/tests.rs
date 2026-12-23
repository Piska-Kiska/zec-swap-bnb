use super::*;
use crate::signature::{testing, MANAGER_KEY};

/// A published test vector, an example of EIP-55 and made-up addresses.
pub(crate) const T1: &str = "t1V9mnyk5Z5cTNMCkLbaDwSskgJZucTLdgW";
pub(crate) const T3: &str = "t3LmX1cxWPPPqL4TZHx42HU3U5ghbFjRiif";
pub(crate) const OWN: &str = "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed";
const DEPOSIT: &str = "0xfB6916095ca1df60bB79Ce92cE3Ea74c37c5d359";
const FEE_TO: &str = "0x00000000000000000000000000000000000000fe";
const DRY_TO_ZEC: &str = include_str!("../../tests/fixtures/dry_to_zec.json");
const DRY_FROM_ZEC: &str = include_str!("../../tests/fixtures/dry_from_zec.json");

pub(crate) fn usdt() -> Coin {
    Coin {
        asset_id: "nep141:bnb-0x55d398326f99059ff775485246999027b3197955.omdep.near".to_owned(),
        decimals: 18,
        contract: Some("0x55d398326f99059fF775485246999027B3197955".to_owned()),
    }
}

fn fee() -> Fee {
    Fee {
        recipient: FEE_TO.to_owned(),
        asked_bps: 80,
        shown_bps: 40,
        cap_bps: 500,
        service_allowance_bps: 25,
    }
}

pub(crate) const NOW: u64 = 1_800_000_000;

pub(crate) fn request(direction: Direction) -> Request {
    let amount = match direction {
        Direction::ToZec => 100_000_000_000_000_000_000,
        Direction::FromZec => 20_000_000,
    };
    Request::new(
        direction,
        usdt(),
        amount,
        T1,
        OWN,
        fee(),
        &deadline(direction, NOW),
    )
    .unwrap()
}

/// An answer such as the service gives, not yet signed.
pub(crate) fn answer(request: &Request, stage: Stage) -> Value {
    let sent: Value = serde_json::from_str(&request.body(stage)).unwrap();
    let from_zec = request.direction() == Direction::FromZec;
    let mut quote = json!({
        "amountIn": request.amount().to_string(),
        "amountInFormatted": "x",
        "amountInUsd": "1",
        "minAmountIn": if from_zec { "19800000".to_owned() } else { request.amount().to_string() },
        "amountOut": "1000000",
        "amountOutFormatted": "x",
        "amountOutUsd": "1",
        "minAmountOut": "990000",
        "timeEstimate": 460,
    });
    if stage != Stage::Price {
        let deposit = if from_zec { T3 } else { DEPOSIT };
        quote["depositAddress"] = json!(deposit);
        quote["deadline"] = json!(request.deadline());
        quote["timeWhenInactive"] = json!(request.deadline());
    }
    json!({ "quote": quote, "quoteRequest": sent, "timestamp": crate::iso(NOW) })
}

fn order_stage() -> Stage {
    Stage::Order(Agreed {
        floor: floor_of(990_000),
        tint_fee_off: false,
    })
}

/// Changes the answer, signs it, and reads it.
fn read(
    request: &Request,
    stage: Stage,
    change: impl FnOnce(&mut Value),
) -> Result<Checked, Error> {
    let mut reply = answer(request, stage);
    change(&mut reply);
    testing::sign(&mut reply);
    request.check_reply(&reply.to_string(), &testing::public(), stage)
}

fn reason(result: Result<Checked, Error>) -> String {
    match result {
        Ok(_) => "accepted".to_owned(),
        Err(Error::Rejected(word)) => word.to_owned(),
        Err(other) => other.code().to_owned(),
    }
}

#[test]
fn both_directions_pass_for_a_price_and_an_order() {
    for direction in [Direction::ToZec, Direction::FromZec] {
        let request = request(direction);
        for stage in [Stage::Price, order_stage()] {
            let checked = read(&request, stage, |_| {}).unwrap();
            assert_eq!(checked.amount_in, request.amount());
            assert_eq!(checked.floor, floor_of(checked.min_out));
            assert_eq!(checked.deposit.is_some(), stage != Stage::Price);
            assert_eq!(checked.deadline.is_some(), stage != Stage::Price);
        }
    }
}

#[test]
fn the_body_says_what_was_asked() {
    let to: Value = serde_json::from_str(&request(Direction::ToZec).body(Stage::Price)).unwrap();
    assert_eq!(to["swapType"], "EXACT_INPUT");
    assert_eq!(to["destinationAsset"], ZEC_ASSET);
    assert_eq!(
        (&to["recipient"], &to["refundTo"]),
        (&json!(T1), &json!(OWN))
    );
    assert_eq!(to["appFees"], json!([{ "recipient": FEE_TO, "fee": 80 }]));
    let from = request(Direction::FromZec);
    let body: Value = serde_json::from_str(&from.body(order_stage())).unwrap();
    assert_eq!(body["swapType"], "FLEX_INPUT");
    assert_eq!(body["originAsset"], ZEC_ASSET);
    assert_eq!(
        (&body["recipient"], &body["refundTo"]),
        (&json!(OWN), &json!(T1))
    );
    assert_eq!(body["dry"], false);
    assert_eq!(body["slippageTolerance"], 100);
    assert_eq!(body["amount"], "20000000");
    let free: Value = serde_json::from_str(&from.without_fee().body(Stage::Price)).unwrap();
    assert!(free.get("appFees").is_none());
}

/// The service's own answers to questions asked with published addresses:
/// the echo, the form of `FLEX_INPUT` and the signature as they really are.
#[test]
fn real_price_answers_pass() {
    for (body, direction) in [
        (DRY_TO_ZEC, Direction::ToZec),
        (DRY_FROM_ZEC, Direction::FromZec),
    ] {
        let reply: Value = serde_json::from_str(body).unwrap();
        let echo = &reply["quoteRequest"];
        let word = |name: &str| echo[name].as_str().unwrap().to_owned();
        let zec = match direction {
            Direction::ToZec => word("recipient"),
            Direction::FromZec => word("refundTo"),
        };
        let amount = word("amount").parse().unwrap();
        let free = Fee {
            asked_bps: 0,
            shown_bps: 0,
            ..fee()
        };
        let request = Request::new(
            direction,
            usdt(),
            amount,
            &zec,
            OWN,
            free,
            &word("deadline"),
        )
        .unwrap();
        let checked = request
            .check_reply(body, MANAGER_KEY, Stage::Price)
            .unwrap();
        assert!(checked.out >= checked.min_out && checked.min_out > 0);
        assert!(checked.tint_fee_off);
        if direction == Direction::FromZec {
            assert_eq!(
                (checked.amount_in, checked.min_in),
                (20_000_001, 19_800_000)
            );
        }
        // Another request does not match the same answer.
        let other = Request::new(
            direction,
            usdt(),
            amount + 1,
            &zec,
            OWN,
            fee(),
            &word("deadline"),
        )
        .unwrap();
        assert_eq!(
            reason(other.check_reply(body, MANAGER_KEY, Stage::Price)),
            "amount"
        );
    }
}

#[test]
fn every_changed_echo_is_refused() {
    let cases: [(&str, Value, &str); 13] = [
        ("dry", json!(true), "terms"),
        ("swapType", json!("ANY_INPUT"), "terms"),
        ("depositType", json!("INTENTS"), "terms"),
        ("recipientType", json!("INTENTS"), "terms"),
        ("refundType", json!("INTENTS"), "terms"),
        ("slippageTolerance", json!(200), "terms"),
        ("deadline", json!("2027-02-01T00:00:00.000Z"), "terms"),
        ("originAsset", json!("nep141:other"), "coin"),
        ("destinationAsset", json!("nep141:other"), "coin"),
        ("amount", json!("1"), "amount"),
        ("recipient", json!(DEPOSIT), "recipient"),
        ("refundTo", json!(T3), "refund"),
        ("appFees", json!("none"), "numbers"),
    ];
    for direction in [Direction::ToZec, Direction::FromZec] {
        let request = request(direction);
        for (name, value, expected) in &cases {
            let got = read(&request, order_stage(), |reply| {
                reply["quoteRequest"][name] = value.clone();
            });
            assert_eq!(reason(got), *expected, "{direction:?} {name}");
        }
    }
}

#[test]
fn an_address_of_the_wallet_may_change_case_and_a_zcash_address_may_not() {
    let to = request(Direction::ToZec);
    let got = read(&to, Stage::Price, |reply| {
        reply["quoteRequest"]["refundTo"] = json!(OWN.to_ascii_lowercase());
        reply["quoteRequest"]["deadline"] = json!(to.deadline().replace(".000Z", "+00:00"));
    });
    assert!(got.is_ok());
    let got = read(&to, Stage::Price, |reply| {
        reply["quoteRequest"]["recipient"] = json!(T1.to_ascii_lowercase());
    });
    assert_eq!(reason(got), "recipient");
}

#[test]
fn fees_are_held_to_the_request_and_the_caps() {
    let request = request(Direction::ToZec);
    let fees = |list: Value| {
        reason(read(&request, Stage::Price, |reply| {
            reply["quoteRequest"]["appFees"] = list;
        }))
    };
    let ours = |fee: u32| json!({ "recipient": FEE_TO.to_ascii_uppercase(), "fee": fee });
    let theirs = |fee: u32| json!({ "recipient": "service", "fee": fee });
    assert_eq!(fees(json!([ours(40), theirs(40)])), "accepted");
    assert_eq!(fees(json!([ours(80), theirs(25)])), "accepted");
    assert_eq!(fees(json!(null)), "accepted");
    assert_eq!(fees(json!([ours(81)])), "fee");
    assert_eq!(fees(json!([ours(80), theirs(26)])), "fee");
    assert_eq!(fees(json!([theirs(106)])), "fee");
    assert_eq!(fees(json!([{ "recipient": "x" }])), "numbers");
    // The part of our entry the service keeps and does not list is counted
    // as its own; nothing is made up when our entry is not there.
    let shares = |list: Value| {
        let checked = read(&request, Stage::Price, |reply| {
            reply["quoteRequest"]["appFees"] = list;
        })
        .unwrap();
        (checked.tint_bps, checked.service_bps)
    };
    assert_eq!(shares(json!([ours(40)])), (40, 40));
    assert_eq!(shares(json!([ours(40), theirs(40)])), (40, 40));
    assert_eq!(shares(json!([ours(40), theirs(10)])), (40, 40));
    assert_eq!(shares(json!([ours(80), theirs(25)])), (80, 25));
    assert_eq!(shares(json!([ours(80)])), (80, 0));
    assert_eq!(shares(json!([])), (0, 0));
    assert_eq!(shares(json!([theirs(20)])), (0, 20));
    let free = request.without_fee();
    let got = read(&free, Stage::Price, |reply| {
        reply["quoteRequest"]["appFees"] = json!([theirs(26)]);
    });
    assert_eq!(reason(got), "fee");
}

#[test]
fn numbers_are_checked() {
    let cases: [(&str, Value, &str); 9] = [
        ("amountIn", json!("1"), "amount"),
        ("amountOut", json!("0"), "numbers"),
        ("amountOut", json!("1.5"), "numbers"),
        ("minAmountOut", json!("0"), "numbers"),
        ("minAmountOut", json!("1000001"), "numbers"),
        ("minAmountOut", json!(null), "numbers"),
        ("minAmountIn", json!("20000001"), "numbers"),
        ("depositMemo", json!("7"), "memo"),
        ("depositMemo", json!(""), "accepted"),
    ];
    let request = request(Direction::FromZec);
    for (name, value, expected) in &cases {
        let got = read(&request, order_stage(), |reply| {
            reply["quote"][name] = value.clone();
        });
        assert_eq!(reason(got), *expected, "{name} {value}");
    }
}

#[test]
fn a_hand_made_payment_may_be_short_by_the_slippage_only() {
    let request = request(Direction::FromZec);
    let least = |value: Value| {
        reason(read(&request, Stage::Price, |reply| {
            reply["quote"]["minAmountIn"] = value;
        }))
    };
    assert_eq!(least(json!("20000000")), "accepted");
    assert_eq!(least(json!("19800000")), "accepted");
    assert_eq!(least(json!("19799998")), "numbers");
    assert_eq!(least(json!("0")), "numbers");
    assert_eq!(least(json!(null)), "numbers");
}

#[test]
fn the_deposit_address_is_of_the_paying_network_and_not_one_of_the_order() {
    let deposit = |direction: Direction, value: Value| {
        reason(read(&request(direction), order_stage(), |reply| {
            reply["quote"]["depositAddress"] = value;
        }))
    };
    let contract = "0x55d398326f99059fF775485246999027B3197955";
    for bad in [
        json!(null),
        json!(""),
        json!(T3),
        json!(OWN),
        json!(OWN.to_ascii_lowercase()),
        json!(contract),
        json!("0x0000000000000000000000000000000000000000"),
    ] {
        assert_eq!(deposit(Direction::ToZec, bad.clone()), "contract", "{bad}");
    }
    let tex = "tex10wur2u9clts5dcpu2vc6qg93uzyj7cca2xm732";
    for bad in [
        json!(null),
        json!(""),
        json!(DEPOSIT),
        json!(T1),
        json!(tex),
    ] {
        assert_eq!(
            deposit(Direction::FromZec, bad.clone()),
            "contract",
            "{bad}"
        );
    }
}

#[test]
fn an_order_needs_a_time_to_pay_by_and_keeps_the_promise() {
    let from = request(Direction::FromZec);
    for value in [json!(null), json!("soon")] {
        let got = read(&from, order_stage(), |reply| {
            reply["quote"]["deadline"] = value.clone();
        });
        assert_eq!(reason(got), "terms", "{value}");
    }
    let got = read(&from, order_stage(), |reply| {
        reply["quote"]["minAmountOut"] = json!("985049");
    });
    assert_eq!(got, Err(Error::PriceMoved));
    let got = read(&from, order_stage(), |reply| {
        reply["quote"]["minAmountOut"] = json!("985050");
    });
    assert!(got.is_ok());
    // The fee shown as off has to be the fee asked.
    let stage = Stage::Order(Agreed {
        floor: 1,
        tint_fee_off: true,
    });
    assert_eq!(read(&from, stage, |_| {}), Err(Error::PriceMoved));
}

#[test]
fn nothing_unsigned_or_changed_after_signing_is_read() {
    let request = request(Direction::FromZec);
    let stage = order_stage();
    let mut reply = answer(&request, stage);
    let read =
        |reply: &Value| reason(request.check_reply(&reply.to_string(), &testing::public(), stage));
    assert_eq!(read(&reply), "signature");
    testing::sign(&mut reply);
    assert_eq!(read(&reply), "accepted");
    reply["quote"]["depositAddress"] = json!(T1);
    assert_eq!(read(&reply), "signature");
    assert_eq!(
        reason(request.check_reply("not json", &testing::public(), stage)),
        "numbers"
    );
}

#[test]
fn what_the_caller_gives_is_checked() {
    let new = |direction, coin: Coin, amount, zec: &str, own: &str, fee: Fee, deadline: &str| {
        Request::new(direction, coin, amount, zec, own, fee, deadline).map_err(|e| e.message())
    };
    let d = deadline(Direction::ToZec, NOW);
    let to = Direction::ToZec;
    let from = Direction::FromZec;
    let tex = "tex10wur2u9clts5dcpu2vc6qg93uzyj7cca2xm732";
    assert!(new(to, usdt(), 1, tex, OWN, fee(), &d).is_ok());
    assert_eq!(
        new(from, usdt(), 1, tex, OWN, fee(), &d),
        Err("zec_address_tex_refund".to_owned())
    );
    assert!(new(to, usdt(), 1, &format!(" {T1}"), OWN, fee(), &d).is_err());
    assert!(new(to, usdt(), 1, &format!("zcash:{T1}"), OWN, fee(), &d).is_err());
    assert!(new(to, usdt(), 0, T1, OWN, fee(), &d).is_err());
    assert!(new(to, usdt(), 1, T1, T1, fee(), &d).is_err());
    let mut coin = usdt();
    coin.asset_id = ZEC_ASSET.to_owned();
    assert!(new(to, coin, 1, T1, OWN, fee(), &d).is_err());
    let high = Fee {
        asked_bps: 501,
        ..fee()
    };
    assert!(new(to, usdt(), 1, T1, OWN, high, &d).is_err());
    let shown = Fee {
        shown_bps: 81,
        ..fee()
    };
    assert!(new(to, usdt(), 1, T1, OWN, shown, &d).is_err());
    assert!(new(to, usdt(), 1, T1, OWN, fee(), "tomorrow").is_err());
}

#[test]
fn the_coin_is_held_against_the_services_list() {
    let body = json!([
        { "assetId": ZEC_ASSET, "blockchain": "zec", "decimals": 8, "symbol": "ZEC" },
        { "assetId": usdt().asset_id, "blockchain": "bsc", "decimals": 18,
          "contractAddress": "0x55d398326f99059ff775485246999027b3197955" },
        { "assetId": "nep141:bnb.omdep.near", "blockchain": "bsc", "decimals": 18 },
        { "odd": "row" },
    ]);
    let list = listed(&body.to_string()).unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(check_listed(&list, &usdt()), Ok(()));
    let bnb = Coin {
        asset_id: "nep141:bnb.omdep.near".to_owned(),
        decimals: 18,
        contract: None,
    };
    assert_eq!(check_listed(&list, &bnb), Ok(()));
    for coin in [
        Coin {
            decimals: 6,
            ..usdt()
        },
        Coin {
            contract: None,
            ..usdt()
        },
        Coin {
            contract: Some(DEPOSIT.to_owned()),
            ..usdt()
        },
        Coin {
            asset_id: "nep141:other".to_owned(),
            ..usdt()
        },
    ] {
        assert_eq!(check_listed(&list, &coin), Err(Error::Rejected("coin")));
    }
    assert!(check_listed(&list[1..], &usdt()).is_err());
    assert!(listed("{}").is_err());
}

#[test]
fn the_services_refusals_are_told_apart() {
    let say = |message: &str| json!({ "message": message }).to_string();
    assert_eq!(
        rejection(&say("Amount is too low for bridge, try at least 132000")),
        Error::BelowMinUnits(132_000)
    );
    assert_eq!(
        rejection(&say(
            "Temporary swap limits: minimum swap amount is $1,000.5"
        )),
        Error::BelowMinUsd("1000.5".to_owned())
    );
    assert_eq!(
        rejection(&say("No liquidity available")),
        Error::Refused("No liquidity available".to_owned())
    );
    // For ZEC the least counts after the room for price moves: 132000 is
    // refused when 133333 is typed and taken when 133334 is.
    let low = say("Amount is too low for bridge, try at least 132000");
    for (direction, least) in [(Direction::FromZec, 133_334), (Direction::ToZec, 132_000)] {
        assert_eq!(
            request(direction).read_answer(400, &low, MANAGER_KEY, Stage::Price),
            Err(Error::BelowMinUnits(least))
        );
    }
    let request = request(Direction::ToZec);
    assert_eq!(
        request
            .read_answer(503, "", MANAGER_KEY, Stage::Price)
            .map_err(|e| e.code()),
        Err("zec_unavailable")
    );
}
