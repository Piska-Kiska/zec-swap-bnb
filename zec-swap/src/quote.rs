//! A quote: the body of the request and the checks of the answer.
//!
//! An answer is believed only when the service's key signed it and
//! everything the owner asked for comes back as asked: the coins, the
//! amount, where the payout and the refund go, the fee. Only then are the
//! numbers read, and for an order the deposit address.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::address::{self, is_deposit_address};
use crate::amount::{whole, ZEC_DECIMALS};
use crate::time::{self, iso, moment};
use crate::{evm, signature, Error};

/// The service's name for native ZEC.
pub const ZEC_ASSET: &str = "nep141:zec.omft.near";
/// The service's name for BNB Chain.
pub const BNB_CHAIN: &str = "bsc";
/// How far the price may move, as the service takes it, in hundredths of a
/// percent. For ZEC paid in it is also how short the payment may be.
pub const SLIPPAGE_BPS: u32 = 100;
/// How much less than the price shown a real order may promise, in
/// hundredths of a percent.
pub const PRICE_ROOM_BPS: u32 = 50;
/// How long a deposit address is asked to stay open when ZEC is paid in by
/// hand.
pub const DEADLINE_FROM_ZEC_SECS: u64 = 4 * 3600;
/// The same when the wallet pays on BNB Chain itself.
pub const DEADLINE_TO_ZEC_SECS: u64 = 3600;
const BPS: u128 = 10_000;
/// The most decimal places a coin given by the caller may have.
const MAX_DECIMALS: u8 = 30;
const MAX_ASSET_ID: usize = 200;

/// Which way the swap goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// A coin on BNB Chain is paid, ZEC comes out.
    ToZec,
    /// ZEC is paid, a coin on BNB Chain comes out.
    FromZec,
}

impl Direction {
    /// The stable name: `to_zec` or `from_zec`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Direction::ToZec => "to_zec",
            Direction::FromZec => "from_zec",
        }
    }
}

/// The deadline to ask for, `now` being seconds since 1970.
pub fn deadline(direction: Direction, now: u64) -> String {
    let wait = match direction {
        Direction::ToZec => DEADLINE_TO_ZEC_SECS,
        Direction::FromZec => DEADLINE_FROM_ZEC_SECS,
    };
    iso(now.saturating_add(wait))
}

/// A coin of BNB Chain, from the caller's own catalog.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Coin {
    /// The service's name for it.
    pub asset_id: String,
    /// Its decimal places.
    pub decimals: u8,
    /// Its token contract; none for BNB itself.
    pub contract: Option<String>,
}

/// A row of the service's list of assets.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Listed {
    /// The service's name for the asset.
    #[serde(rename = "assetId")]
    pub asset_id: String,
    /// The network it is on.
    pub blockchain: String,
    /// Its decimal places.
    pub decimals: u8,
    /// Its token contract, when it has one.
    #[serde(rename = "contractAddress", default)]
    pub contract: Option<String>,
}

/// Reads the service's list of assets. A row of another shape is passed
/// over.
pub fn listed(body: &str) -> Result<Vec<Listed>, Error> {
    let rows: Vec<Value> = serde_json::from_str(body)
        .map_err(|error| Error::Unavailable(format!("tokens: {error}")))?;
    Ok(rows
        .into_iter()
        .filter_map(|row| serde_json::from_value(row).ok())
        .collect())
}

/// Holds the caller's coin against the service's list: the same asset has to
/// be on BNB Chain with the same places and contract, and ZEC has to be
/// there as ZEC.
pub fn check_listed(list: &[Listed], coin: &Coin) -> Result<(), Error> {
    let same_contract =
        |listed: &Option<String>| match (listed.as_deref(), coin.contract.as_deref()) {
            (None | Some(""), None) => true,
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            _ => false,
        };
    let zec = list.iter().any(|row| {
        row.asset_id == ZEC_ASSET && row.blockchain == "zec" && row.decimals == ZEC_DECIMALS
    });
    let other = list.iter().any(|row| {
        row.asset_id == coin.asset_id
            && row.blockchain == BNB_CHAIN
            && row.decimals == coin.decimals
            && same_contract(&row.contract)
    });
    if zec && other {
        Ok(())
    } else {
        Err(Error::Rejected("coin"))
    }
}

/// The fee, as the caller's own rules give it. All in hundredths of a
/// percent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fee {
    /// Who the caller's entry is paid to.
    pub recipient: String,
    /// What the entry asks for; zero asks for no fee at all.
    pub asked_bps: u32,
    /// The part of it that is the caller's own; never above what is asked.
    pub shown_bps: u32,
    /// The most a quote may charge in all.
    pub cap_bps: u32,
    /// The most the service may add to what was asked.
    pub service_allowance_bps: u32,
}

/// A swap as the owner asked for it, already validated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    direction: Direction,
    coin: Coin,
    amount: u128,
    zec_address: String,
    own_address: String,
    fee: Fee,
    deadline: String,
}

/// What the owner was shown and agreed to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Agreed {
    /// The least to arrive, as shown: [`Checked::floor`] of the price.
    pub floor: u128,
    /// Whether the price was one without the caller's fee.
    pub tint_fee_off: bool,
}

/// What is being asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// A price only (`dry`): no deposit address.
    Price,
    /// A real order, held to what was agreed to.
    Order(Agreed),
}

/// An answer that passed every check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// Where to pay; none for a price only.
    pub deposit: Option<String>,
    /// What is to be paid, in the smallest units of the coin given.
    pub amount_in: u128,
    /// The least payment that is still accepted; `amount_in` for a payment
    /// on BNB Chain.
    pub min_in: u128,
    /// What the service expects to pay out.
    pub out: u128,
    /// The least the service promises to pay out.
    pub min_out: u128,
    /// The least to show: [`floor_of`] the promise.
    pub floor: u128,
    /// How long the swap takes once the deposit is in; zero when not said.
    pub seconds: u64,
    /// The caller's share of the fee, as the answer lists it.
    pub tint_bps: u32,
    /// The service's share.
    pub service_bps: u32,
    /// Asked with no fee of the caller's.
    pub tint_fee_off: bool,
    /// When the order's address closes, seconds since 1970.
    pub deadline: Option<u64>,
    /// When the service starts to treat a payment as late.
    pub inactive_at: Option<u64>,
    /// When the service says it made the quote.
    pub quoted_at: Option<u64>,
}

/// The least to show for a promise of `min_out`, with the room a real order
/// is allowed below the price.
pub fn floor_of(min_out: u128) -> u128 {
    min_out.saturating_sub(part(min_out, PRICE_ROOM_BPS))
}

/// `bps` hundredths of a percent of `amount`, rounded down.
fn part(amount: u128, bps: u32) -> u128 {
    let bps = u128::from(bps);
    // Split so that no product of a large amount overflows.
    let high = (amount / BPS).saturating_mul(bps);
    let low = (amount % BPS).saturating_mul(bps) / BPS;
    high.saturating_add(low)
}

impl Request {
    /// Checks everything the caller gives. `amount` is in the smallest
    /// units of the coin paid; `zec_address` is [`address::Address::sent`];
    /// `own_address` is the wallet's own address on BNB Chain; `deadline`
    /// is what [`deadline`] wrote.
    pub fn new(
        direction: Direction,
        coin: Coin,
        amount: u128,
        zec_address: &str,
        own_address: &str,
        fee: Fee,
        deadline: &str,
    ) -> Result<Self, Error> {
        // Only the narrowed form is sent, so that the payout is one.
        if address::parse_for(zec_address, direction)?.sent != zec_address {
            return Err(Error::Input("address"));
        }
        if !evm::is_address(own_address) || evm::is_zero(own_address) {
            return Err(Error::Input("own"));
        }
        if coin.asset_id.is_empty()
            || coin.asset_id.len() > MAX_ASSET_ID
            || coin.asset_id == ZEC_ASSET
            || coin.decimals > MAX_DECIMALS
            || coin
                .contract
                .as_deref()
                .is_some_and(|contract| !evm::is_address(contract) || evm::is_zero(contract))
        {
            return Err(Error::Input("coin"));
        }
        if amount == 0 {
            return Err(Error::Amount("zec_amount"));
        }
        if fee.shown_bps > fee.asked_bps
            || fee.asked_bps > fee.cap_bps
            || u128::from(fee.cap_bps) > BPS
            || (fee.asked_bps > 0 && fee.recipient.is_empty())
        {
            return Err(Error::Input("fee"));
        }
        if time::parse(deadline).is_none() {
            return Err(Error::Input("deadline"));
        }
        Ok(Request {
            direction,
            coin,
            amount,
            zec_address: zec_address.to_owned(),
            own_address: own_address.to_owned(),
            fee,
            deadline: deadline.to_owned(),
        })
    }

    /// The same swap with no fee asked, for when the service has to be
    /// asked without the partner key.
    pub fn without_fee(&self) -> Request {
        let mut free = self.clone();
        free.fee.asked_bps = 0;
        free.fee.shown_bps = 0;
        free
    }

    /// Which way it goes.
    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// The coin of BNB Chain.
    pub fn coin(&self) -> &Coin {
        &self.coin
    }

    /// What is paid, in the smallest units of the coin paid.
    pub fn amount(&self) -> u128 {
        self.amount
    }

    /// The Zcash address: the payout going to ZEC, the refund coming from it.
    pub fn zec_address(&self) -> &str {
        &self.zec_address
    }

    /// The wallet's own address on BNB Chain.
    pub fn own_address(&self) -> &str {
        &self.own_address
    }

    /// The deadline asked for.
    pub fn deadline(&self) -> &str {
        &self.deadline
    }

    fn swap_type(&self) -> &'static str {
        // A payment made by hand may come in a little short or over and is
        // still accepted; on BNB Chain the wallet pays exactly.
        match self.direction {
            Direction::ToZec => "EXACT_INPUT",
            Direction::FromZec => "FLEX_INPUT",
        }
    }

    /// The assets paid and received, the recipient and the refund address.
    fn sides(&self) -> [&str; 4] {
        let coin = self.coin.asset_id.as_str();
        match self.direction {
            Direction::ToZec => [coin, ZEC_ASSET, &self.zec_address, &self.own_address],
            Direction::FromZec => [ZEC_ASSET, coin, &self.own_address, &self.zec_address],
        }
    }

    /// The body of `POST /v0/quote`.
    pub fn body(&self, stage: Stage) -> String {
        let [origin, destination, recipient, refund] = self.sides();
        let mut body = json!({
            "dry": stage == Stage::Price,
            "swapType": self.swap_type(),
            "slippageTolerance": SLIPPAGE_BPS,
            "originAsset": origin,
            "depositType": "ORIGIN_CHAIN",
            "destinationAsset": destination,
            "amount": self.amount.to_string(),
            "recipient": recipient,
            "recipientType": "DESTINATION_CHAIN",
            "refundTo": refund,
            "refundType": "ORIGIN_CHAIN",
            "deadline": self.deadline,
        });
        if let Some(fields) = body.as_object_mut().filter(|_| self.fee.asked_bps > 0) {
            fields.insert(
                "appFees".to_owned(),
                json!([{ "recipient": self.fee.recipient, "fee": self.fee.asked_bps }]),
            );
        }
        body.to_string()
    }

    /// Reads the HTTP answer to [`Request::body`]. `signer` is the service's
    /// key, [`signature::MANAGER_KEY`] outside tests.
    pub fn read_answer(
        &self,
        status: u16,
        body: &str,
        signer: &str,
        stage: Stage,
    ) -> Result<Checked, Error> {
        match status {
            200 | 201 => self.check_reply(body, signer, stage),
            400 => Err(self.least_to_type(rejection(body))),
            other => Err(Error::Unavailable(format!("quote: {other}"))),
        }
    }

    /// A refusal of too small an amount, naming the least that is taken. For
    /// ZEC the service holds its least against the payment less the room for
    /// price moves, so the amount to type is that much more, rounded up.
    fn least_to_type(&self, error: Error) -> Error {
        match (self.direction, error) {
            (Direction::FromZec, Error::BelowMinUnits(least)) => {
                let kept = BPS.saturating_sub(u128::from(SLIPPAGE_BPS)).max(1);
                Error::BelowMinUnits(least.saturating_mul(BPS).div_ceil(kept))
            }
            (_, error) => error,
        }
    }

    /// The signature first, then everything the answer says.
    pub fn check_reply(&self, body: &str, signer: &str, stage: Stage) -> Result<Checked, Error> {
        let reply: Value = serde_json::from_str(body).map_err(|_| Error::Rejected("numbers"))?;
        if !signature::verifies(&reply, signer) {
            return Err(Error::Rejected("signature"));
        }
        let (Some(echo), Some(terms)) = (reply.get("quoteRequest"), reply.get("quote")) else {
            return Err(Error::Rejected("numbers"));
        };
        self.check_echo(echo, terms, stage)?;
        let (tint_bps, service_bps) = self.check_fees(echo)?;
        let figure = |name: &str| terms.get(name).and_then(Value::as_str).and_then(whole);
        let (Some(out), Some(min_out)) = (figure("amountOut"), figure("minAmountOut")) else {
            return Err(Error::Rejected("numbers"));
        };
        let min_in = figure("minAmountIn");
        if out == 0 || min_out == 0 || min_out > out {
            return Err(Error::Rejected("numbers"));
        }
        if min_in.is_some_and(|least| least > self.amount) {
            return Err(Error::Rejected("numbers"));
        }
        let min_in = match self.direction {
            Direction::ToZec => min_in.unwrap_or(self.amount),
            Direction::FromZec => {
                let allowed = self.amount.saturating_sub(
                    // Rounded up, so the floor is the service's rounded down.
                    part(self.amount, SLIPPAGE_BPS).saturating_add(1),
                );
                min_in
                    .filter(|least| *least >= allowed && *least > 0)
                    .ok_or(Error::Rejected("numbers"))?
            }
        };
        let deposit = match stage {
            Stage::Price => None,
            Stage::Order(_) => Some(self.check_deposit(&reply, terms)?),
        };
        match terms.get("depositMemo") {
            None | Some(Value::Null) => {}
            Some(Value::String(memo)) if memo.is_empty() => {}
            Some(_) => return Err(Error::Rejected("memo")),
        }
        let (deadline, inactive_at) = match stage {
            Stage::Price => (None, None),
            Stage::Order(_) => self.check_times(terms)?,
        };
        let checked = Checked {
            deposit,
            amount_in: self.amount,
            min_in,
            out,
            min_out,
            floor: floor_of(min_out),
            seconds: seconds(terms.get("timeEstimate")),
            tint_bps,
            service_bps,
            tint_fee_off: self.fee.asked_bps == 0,
            deadline,
            inactive_at,
            // Signed with the rest.
            quoted_at: reply
                .get("timestamp")
                .and_then(Value::as_str)
                .and_then(time::parse),
        };
        if let Stage::Order(agreed) = stage {
            if checked.min_out < agreed.floor || checked.tint_fee_off != agreed.tint_fee_off {
                return Err(Error::PriceMoved);
            }
        }
        Ok(checked)
    }

    fn check_echo(&self, echo: &Value, terms: &Value, stage: Stage) -> Result<(), Error> {
        let word = |name: &str| echo.get(name).and_then(Value::as_str).unwrap_or_default();
        let [origin, destination, recipient, refund] = self.sides();
        if echo.get("dry").and_then(Value::as_bool) != Some(stage == Stage::Price)
            || word("swapType") != self.swap_type()
            || word("depositType") != "ORIGIN_CHAIN"
            || word("recipientType") != "DESTINATION_CHAIN"
            || word("refundType") != "ORIGIN_CHAIN"
            || basis_points(echo.get("slippageTolerance")) != Some(SLIPPAGE_BPS)
            || moment(word("deadline")) != moment(&self.deadline)
        {
            return Err(Error::Rejected("terms"));
        }
        if word("originAsset") != origin || word("destinationAsset") != destination {
            return Err(Error::Rejected("coin"));
        }
        let amount_in = terms
            .get("amountIn")
            .and_then(Value::as_str)
            .and_then(whole);
        if word("amount") != self.amount.to_string() || amount_in != Some(self.amount) {
            return Err(Error::Rejected("amount"));
        }
        // Capital letters mean nothing in an address of BNB Chain; a Zcash
        // address has to come back exactly as sent.
        let same = |echoed: &str, asked: &str| {
            if asked == self.own_address {
                echoed.eq_ignore_ascii_case(asked)
            } else {
                echoed == asked
            }
        };
        if !same(word("recipient"), recipient) {
            return Err(Error::Rejected("recipient"));
        }
        if !same(word("refundTo"), refund) {
            return Err(Error::Rejected("refund"));
        }
        Ok(())
    }

    /// The caller's entry as asked, nobody else's above the service's own.
    fn check_fees(&self, echo: &Value) -> Result<(u32, u32), Error> {
        let entries: &[Value] = match echo.get("appFees") {
            None | Some(Value::Null) => &[],
            Some(Value::Array(list)) => list,
            Some(_) => return Err(Error::Rejected("numbers")),
        };
        let mut tint = 0u32;
        let mut service = 0u32;
        for entry in entries {
            let (Some(recipient), Some(fee)) = (
                entry.get("recipient").and_then(Value::as_str),
                basis_points(entry.get("fee")),
            ) else {
                return Err(Error::Rejected("numbers"));
            };
            if recipient.eq_ignore_ascii_case(&self.fee.recipient) {
                tint = tint.saturating_add(fee);
            } else {
                service = service.saturating_add(fee);
            }
        }
        let asked = self.fee.asked_bps;
        // The service keeps a part of the caller's entry for itself and
        // lists only what is left of it. The missing part is charged all
        // the same, so it is counted as the service's.
        let kept = if tint > 0 {
            asked.saturating_sub(tint)
        } else {
            0
        };
        let service = service.max(kept);
        let total = tint.saturating_add(service);
        if tint > asked
            || total > asked.saturating_add(self.fee.service_allowance_bps)
            || total > self.fee.cap_bps
        {
            return Err(Error::Rejected("fee"));
        }
        Ok((tint, service))
    }

    /// An address of the paying network that is none of the order's own.
    fn check_deposit(&self, reply: &Value, terms: &Value) -> Result<String, Error> {
        let address = terms
            .get("depositAddress")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let good = match self.direction {
            Direction::ToZec => {
                evm::is_address(address)
                    && !evm::is_zero(address)
                    && !address.eq_ignore_ascii_case(&self.own_address)
                    && !self
                        .coin
                        .contract
                        .as_deref()
                        .is_some_and(|contract| address.eq_ignore_ascii_case(contract))
            }
            Direction::FromZec => is_deposit_address(address) && address != self.zec_address,
        };
        if !good {
            return Err(Error::Rejected("contract"));
        }
        if reply
            .get("signature")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .is_empty()
        {
            return Err(Error::Rejected("signature"));
        }
        Ok(address.to_owned())
    }

    /// The times of an order. A payment made by hand needs to be told until
    /// when, so for ZEC paid in an order without a readable time is refused.
    fn check_times(&self, terms: &Value) -> Result<(Option<u64>, Option<u64>), Error> {
        let read = |name: &str| -> Result<Option<u64>, Error> {
            match terms.get(name) {
                None | Some(Value::Null) => Ok(None),
                Some(value) => {
                    let parsed = value.as_str().and_then(time::parse);
                    if parsed.is_none() && self.direction == Direction::FromZec {
                        return Err(Error::Rejected("terms"));
                    }
                    Ok(parsed)
                }
            }
        };
        let times = (read("deadline")?, read("timeWhenInactive")?);
        if self.direction == Direction::FromZec && times.0.is_none() {
            return Err(Error::Rejected("terms"));
        }
        Ok(times)
    }
}

fn basis_points(value: Option<&Value>) -> Option<u32> {
    match value? {
        Value::Number(number) => number.as_u64().and_then(|whole| u32::try_from(whole).ok()),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// How long, from a number or numeric text; anything else is "not said".
fn seconds(value: Option<&Value>) -> u64 {
    let parsed = match value {
        Some(Value::Number(number)) => number.as_f64(),
        Some(Value::String(text)) => text.trim().parse::<f64>().ok(),
        _ => None,
    };
    match parsed {
        // Only shown; the range keeps the conversion exact.
        Some(seconds) if seconds.is_finite() && seconds > 0.0 && seconds < 1e9 => {
            seconds.round() as u64
        }
        _ => 0,
    }
}

/// A rejection by the service, told apart: a minimum in dollars, a minimum
/// for the bridge in the coin's smallest units, or something else.
pub fn rejection(body: &str) -> Error {
    let message = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    if let Some(rest) = message.strip_prefix("Temporary swap limits: minimum swap amount is $") {
        let usd: String = rest
            .chars()
            .take_while(|ch| ch.is_ascii_digit() || *ch == ',' || *ch == '.')
            .filter(|ch| *ch != ',')
            .collect();
        if !usd.is_empty() {
            return Error::BelowMinUsd(usd);
        }
    }
    if let Some(rest) = message.strip_prefix("Amount is too low for bridge, try at least ") {
        let units: String = rest.chars().take_while(char::is_ascii_digit).collect();
        if let Some(least) = whole(&units) {
            return Error::BelowMinUnits(least);
        }
    }
    Error::Refused(message.chars().take(200).collect())
}

#[cfg(test)]
pub(crate) mod tests;
