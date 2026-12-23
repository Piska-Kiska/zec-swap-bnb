//! What the web page and the command line share: the three coins of the
//! example and a price request made from typed text.
//!
//! Only prices are asked for. A [`PriceRequest`] can build nothing but a
//! `"dry": true` body, so neither of them can create an order.

#![forbid(unsafe_code)]

use serde_json::{json, Value};
use zec_swap::quote::{self, Coin, Fee, Request, Stage};
use zec_swap::{address, amount, signature, Direction, Error};

/// Where the service answers.
pub const SERVICE: &str = "https://1click.chaindefuser.com";

/// The coins of BNB Chain the example offers: symbol, asset id, contract.
const COINS: [(&str, &str, Option<&str>); 3] = [
    (
        "USDT",
        "nep141:bnb-0x55d398326f99059ff775485246999027b3197955.omdep.near",
        Some("0x55d398326f99059ff775485246999027b3197955"),
    ),
    (
        "USDC",
        "nep141:bnb-0x8ac76a51cc950d9822d68b83fe1ad97b32cd580d.omdep.near",
        Some("0x8ac76a51cc950d9822d68b83fe1ad97b32cd580d"),
    ),
    ("BNB", "nep141:bnb.omdep.near", None),
];
/// All three have eighteen places on BNB Chain.
const COIN_DECIMALS: u8 = 18;

/// Reads `to_zec` or `from_zec`.
pub fn direction(name: &str) -> Result<Direction, Error> {
    match name {
        "to_zec" => Ok(Direction::ToZec),
        "from_zec" => Ok(Direction::FromZec),
        _ => Err(Error::Input("direction")),
    }
}

fn coin(symbol: &str) -> Result<(&'static str, Coin), Error> {
    COINS
        .iter()
        .find(|(name, _, _)| name.eq_ignore_ascii_case(symbol))
        .map(|(name, asset_id, contract)| {
            let coin = Coin {
                asset_id: (*asset_id).to_owned(),
                decimals: COIN_DECIMALS,
                contract: contract.map(str::to_owned),
            };
            (*name, coin)
        })
        .ok_or(Error::Input("coin"))
}

/// An address check as JSON: what was typed and what would be sent.
pub fn address_json(input: &str, direction: Direction) -> Result<String, Error> {
    let found = address::parse_for(input, direction)?;
    Ok(json!({
        "kind": found.kind.as_str(),
        "shown": found.shown,
        "sent": found.sent,
        "narrowed": found.narrowed,
    })
    .to_string())
}

/// A request for a price, built from typed text. The example adds no fee of
/// its own.
pub struct PriceRequest {
    request: Request,
    /// The coin that is paid and its decimal places.
    paid: (&'static str, u8),
}

impl PriceRequest {
    /// `amount` is in the coin that is paid: the BNB Chain coin for
    /// `to_zec`, ZEC for `from_zec`. `now` is seconds since 1970.
    pub fn new(
        direction: Direction,
        symbol: &str,
        amount: &str,
        zec_address: &str,
        own_address: &str,
        now: u64,
    ) -> Result<Self, Error> {
        let (symbol, coin) = coin(symbol)?;
        let paid = match direction {
            Direction::ToZec => (symbol, coin.decimals),
            Direction::FromZec => ("ZEC", amount::ZEC_DECIMALS),
        };
        let zec = address::parse_for(zec_address, direction)?;
        let fee = Fee {
            recipient: String::new(),
            asked_bps: 0,
            shown_bps: 0,
            cap_bps: 500,
            service_allowance_bps: 25,
        };
        let request = Request::new(
            direction,
            coin,
            amount::parse(amount, paid.1)?,
            &zec.sent,
            own_address.trim(),
            fee,
            &quote::deadline(direction, now),
        )?;
        Ok(PriceRequest { request, paid })
    }

    /// The body of `POST /v0/quote`, always with `"dry": true`.
    pub fn body(&self) -> String {
        self.request.body(Stage::Price)
    }

    /// Holds the coin against the body of `GET /v0/tokens`.
    pub fn check_tokens(&self, body: &str) -> Result<(), Error> {
        quote::check_listed(&quote::listed(body)?, self.request.coin())
    }

    /// An error in words of the example: `code` or `code: detail`, with a
    /// least amount in whole coins, as it can be typed.
    pub fn explain(&self, error: &Error) -> String {
        match error {
            Error::BelowMinUnits(units) => {
                let (symbol, places) = self.paid;
                let least = amount::format(*units, places);
                format!("{}: {least} {symbol}", error.code())
            }
            Error::BelowMinUsd(usd) => format!("{}: {usd} US dollars", error.code()),
            _ => error.message(),
        }
    }

    /// Checks the signed answer and gives its figures as JSON, in whole
    /// coins.
    pub fn read(&self, status: u16, body: &str) -> Result<String, Error> {
        self.read_signed(status, body, signature::MANAGER_KEY)
    }

    fn read_signed(&self, status: u16, body: &str, signer: &str) -> Result<String, Error> {
        let checked = self
            .request
            .read_answer(status, body, signer, Stage::Price)?;
        let paid = self.paid.1;
        let received = match self.request.direction() {
            Direction::ToZec => amount::ZEC_DECIMALS,
            Direction::FromZec => self.request.coin().decimals,
        };
        let sent: Value = json!({
            "pay": amount::format(checked.amount_in, paid),
            "leastPay": amount::format(checked.min_in, paid),
            "expected": amount::format(checked.out, received),
            "least": amount::format(checked.floor, received),
            "seconds": checked.seconds,
        });
        Ok(sent.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: &str = "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed";
    const T1: &str = "t1V9mnyk5Z5cTNMCkLbaDwSskgJZucTLdgW";

    #[test]
    fn a_price_request_is_always_dry() -> Result<(), Error> {
        for (direction, amount) in [(Direction::ToZec, "25.5"), (Direction::FromZec, "0.2")] {
            for (symbol, _, _) in COINS {
                let asked = PriceRequest::new(direction, symbol, amount, T1, OWN, 1_800_000_000)?;
                let body: Value = serde_json::from_str(&asked.body())
                    .map_err(|error| Error::Unavailable(error.to_string()))?;
                assert_eq!(body.get("dry"), Some(&Value::Bool(true)));
                assert_eq!(body.get("appFees"), None);
            }
        }
        Ok(())
    }

    #[test]
    fn typed_text_is_refused_with_a_code() {
        let code = |direction, symbol, amount, zec, own| {
            PriceRequest::new(direction, symbol, amount, zec, own, 1_800_000_000)
                .err()
                .map(|error| error.code())
        };
        let from = Direction::FromZec;
        assert_eq!(code(from, "DOGE", "1", T1, OWN), Some("zec_input"));
        assert_eq!(code(from, "USDT", "1,5", T1, OWN), Some("zec_amount"));
        assert_eq!(
            code(from, "USDT", "0.000000001", T1, OWN),
            Some("zec_amount_places")
        );
        assert_eq!(code(from, "USDT", "1", "abc", OWN), Some("zec_address"));
        assert_eq!(code(from, "USDT", "1", T1, "0x12"), Some("zec_input"));
        assert!(direction("sideways").is_err());
    }

    #[test]
    fn a_least_amount_is_named_as_it_can_be_typed() -> Result<(), Error> {
        let asked = |direction| PriceRequest::new(direction, "usdt", "0.1", T1, OWN, 1_800_000_000);
        let too_low = Error::BelowMinUnits(133_334);
        assert_eq!(
            asked(Direction::FromZec)?.explain(&too_low),
            "zec_below_min: 0.00133334 ZEC"
        );
        let too_low = Error::BelowMinUnits(940_195_470_670_562_269);
        assert_eq!(
            asked(Direction::ToZec)?.explain(&too_low),
            "zec_below_min: 0.940195470670562269 USDT"
        );
        Ok(())
    }

    #[test]
    fn an_unsigned_answer_is_not_read() -> Result<(), Error> {
        let asked = PriceRequest::new(Direction::FromZec, "USDT", "0.2", T1, OWN, 1_800_000_000)?;
        let refused = asked.read(200, "{}").err().map(|error| error.message());
        assert_eq!(refused.as_deref(), Some("zec_rejected: signature"));
        Ok(())
    }
}
