//! Where an order stands, as `GET /v0/status` says it. These answers are not
//! signed: they are shown and followed, and nothing is paid because of them.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::Error;

/// The longest deposit address or transaction hash passed on.
const MAX_WORD: usize = 128;
const MAX_AMOUNT: usize = 40;
const MAX_REASON: usize = 64;

/// The state of an order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// No deposit has been seen.
    Awaiting,
    /// No deposit has been seen and the deadline has passed. It can still
    /// turn into any later state.
    Expired,
    /// The service used a word not known here.
    Unknown,
    /// Less than the least amount came in.
    Incomplete,
    /// The deposit is in and the swap is going on.
    Pending,
    /// The swap failed.
    Failed,
    /// The payment was sent back.
    Refunded,
    /// Paid out.
    Done,
}

impl State {
    /// How far along the state is: an order only moves to a higher rank.
    pub(crate) const fn rank(self) -> u8 {
        match self {
            State::Awaiting => 0,
            State::Expired => 1,
            State::Unknown => 2,
            State::Incomplete => 3,
            State::Pending => 4,
            State::Failed => 5,
            State::Refunded | State::Done => 6,
        }
    }

    fn of(word: &str) -> State {
        match word.trim().to_ascii_uppercase().as_str() {
            "PENDING_DEPOSIT" => State::Awaiting,
            "INCOMPLETE_DEPOSIT" => State::Incomplete,
            "KNOWN_DEPOSIT_TX" | "PROCESSING" => State::Pending,
            "SUCCESS" => State::Done,
            "REFUNDED" => State::Refunded,
            "FAILED" => State::Failed,
            _ => State::Unknown,
        }
    }
}

/// One answer about an order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// Where it stands.
    pub state: State,
    /// The payment on the network paid from.
    pub origin_hash: Option<String>,
    /// The payout, once done.
    pub payout_hash: Option<String>,
    /// How much came in, as a decimal in the coin paid.
    pub deposited: Option<String>,
    /// What was paid out, once done, as a decimal in the coin received.
    pub paid_out: Option<String>,
    /// How much was sent back, as a decimal in the coin paid.
    pub refunded: Option<String>,
    /// The service's word for why.
    pub refund_reason: Option<String>,
    /// The service's own time when it answered, from the `Date` header.
    #[serde(skip)]
    pub served_at: Option<u64>,
}

impl Report {
    /// The answer with the `Date` header it came with, where there was one.
    #[must_use]
    pub fn served(mut self, date: Option<&str>) -> Self {
        self.served_at = date.and_then(crate::time::http_date);
        self
    }
}

fn is_word(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_WORD && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The path of the status of a deposit address.
pub fn status_path(deposit: &str) -> Result<String, Error> {
    if !is_word(deposit) {
        return Err(Error::Input("word"));
    }
    Ok(format!("/v0/status?depositAddress={deposit}"))
}

/// The body of `POST /v0/deposit/submit`: which transaction paid an order.
pub fn submit_body(deposit: &str, hash: &str) -> Result<String, Error> {
    if !is_word(deposit) || !is_word(hash) {
        return Err(Error::Input("word"));
    }
    Ok(json!({ "depositAddress": deposit, "txHash": hash }).to_string())
}

/// The first hash of a list of `{ "hash": … }` rows or of plain hashes.
fn first_hash(rows: Option<&Value>) -> Option<String> {
    rows?
        .as_array()?
        .iter()
        .filter_map(|row| row.get("hash").unwrap_or(row).as_str())
        .find(|hash| is_word(hash))
        .map(str::to_owned)
}

/// An amount above zero, written as text or as a number.
fn amount_text(value: Option<&Value>) -> Option<String> {
    let text = match value? {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => return None,
    };
    (text.len() <= MAX_AMOUNT
        && text.bytes().all(|b| b.is_ascii_digit() || b == b'.')
        && text.bytes().any(|b| b.is_ascii_digit() && b != b'0'))
    .then_some(text)
}

/// Reads the HTTP answer. "Not found" is what the service says before it has
/// seen anything. `deposit` is the address asked about: an answer that names
/// another one is about another order and is not taken.
pub fn read_status(deposit: &str, http_status: u16, body: &str) -> Result<Report, Error> {
    let empty = Report {
        state: State::Awaiting,
        origin_hash: None,
        payout_hash: None,
        deposited: None,
        refunded: None,
        refund_reason: None,
        paid_out: None,
        served_at: None,
    };
    match http_status {
        404 => return Ok(empty),
        200 => {}
        other => return Err(Error::Unavailable(format!("status: {other}"))),
    }
    let reply: Value = serde_json::from_str(body)
        .map_err(|error| Error::Unavailable(format!("status: {error}")))?;
    let Some(word) = reply.get("status").and_then(Value::as_str) else {
        return Err(Error::Unavailable("status: no state".to_owned()));
    };
    let named = reply
        .pointer("/quoteResponse/quote/depositAddress")
        .and_then(Value::as_str);
    // Capital letters mean nothing in an address of BNB Chain alone.
    let same = |named: &str| {
        named == deposit || (deposit.starts_with("0x") && named.eq_ignore_ascii_case(deposit))
    };
    if named.is_some_and(|named| !same(named)) {
        return Err(Error::Unavailable("status: another order".to_owned()));
    }
    let state = State::of(word);
    let detail = |name: &str| reply.get("swapDetails").and_then(|found| found.get(name));
    let refunded = state == State::Refunded;
    Ok(Report {
        state,
        origin_hash: first_hash(detail("originChainTxHashes")),
        payout_hash: first_hash(detail("destinationChainTxHashes"))
            .filter(|_| state == State::Done),
        deposited: amount_text(detail("depositedAmountFormatted")),
        paid_out: amount_text(detail("amountOutFormatted")).filter(|_| state == State::Done),
        refunded: amount_text(detail("refundedAmountFormatted")).filter(|_| refunded),
        refund_reason: detail("refundReason")
            .and_then(Value::as_str)
            .filter(|reason| {
                !reason.is_empty()
                    && reason.len() <= MAX_REASON
                    && reason
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
            .map(str::to_owned),
        served_at: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(word: &str) -> Report {
        let body = json!({
            "status": word,
            "swapDetails": {
                "originChainTxHashes": [{ "hash": "abc123", "explorerUrl": "x" }],
                "destinationChainTxHashes": ["0xdef456"],
                "depositedAmountFormatted": "0.2",
                "refundedAmountFormatted": "0.19968",
                "refundReason": "PARTIAL_DEPOSIT",
                "amountOutFormatted": "1.49",
            }
        });
        read_status("t1abc", 200, &body.to_string()).unwrap()
    }

    #[test]
    fn every_word_has_its_state() {
        for (word, state) in [
            ("PENDING_DEPOSIT", State::Awaiting),
            ("INCOMPLETE_DEPOSIT", State::Incomplete),
            ("KNOWN_DEPOSIT_TX", State::Pending),
            ("PROCESSING", State::Pending),
            ("SUCCESS", State::Done),
            ("REFUNDED", State::Refunded),
            ("FAILED", State::Failed),
            ("SOMETHING_NEW", State::Unknown),
        ] {
            assert_eq!(said(word).state, state, "{word}");
        }
    }

    #[test]
    fn an_answer_about_another_order_is_not_taken() {
        let about = |deposit: &str, named: &str| {
            let body = json!({ "status": "SUCCESS",
                "quoteResponse": { "quote": { "depositAddress": named } } });
            read_status(deposit, 200, &body.to_string())
        };
        assert!(about("t1abc", "t1other").is_err());
        assert!(about("t1abc", "t1ABC").is_err());
        assert!(about("t1abc", "t1abc").is_ok());
        assert!(about("0xab12", "0xAB12").is_ok());
        assert!(about("0xab12", "0xab13").is_err());
    }

    #[test]
    fn the_date_header_is_read_as_the_service_time() {
        let empty = || read_status("t1abc", 404, "").unwrap();
        let at = |text| empty().served(Some(text)).served_at;
        assert_eq!(at("Fri, 15 Jan 2027 08:00:00 GMT"), Some(1_800_000_000));
        assert_eq!(at("Fri, 15 Jan 2027 08:00:00 CET"), None);
        assert_eq!(at("yesterday"), None);
        assert_eq!(empty().served(None).served_at, None);
    }

    #[test]
    fn details_count_only_where_they_belong() {
        let done = said("SUCCESS");
        assert_eq!(done.origin_hash.as_deref(), Some("abc123"));
        assert_eq!(done.payout_hash.as_deref(), Some("0xdef456"));
        assert_eq!(done.paid_out.as_deref(), Some("1.49"));
        assert_eq!(
            (done.deposited.as_deref(), done.refunded),
            (Some("0.2"), None)
        );
        let back = said("REFUNDED");
        assert_eq!((back.payout_hash, back.paid_out), (None, None));
        assert_eq!(back.refunded.as_deref(), Some("0.19968"));
        assert_eq!(back.refund_reason.as_deref(), Some("PARTIAL_DEPOSIT"));
    }

    #[test]
    fn nothing_seen_and_broken_answers() {
        assert_eq!(
            read_status("t1abc", 404, "").unwrap().state,
            State::Awaiting
        );
        assert!(read_status("t1abc", 500, "{}").is_err());
        assert!(read_status("t1abc", 200, "{}").is_err());
        assert!(read_status("t1abc", 200, "nonsense").is_err());
        let odd = json!({ "status": "REFUNDED", "swapDetails": {
            "originChainTxHashes": [{ "hash": "<script>" }],
            "refundedAmountFormatted": "0",
            "refundReason": "a b<",
        }});
        let report = read_status("t1abc", 200, &odd.to_string()).unwrap();
        assert_eq!(
            (report.origin_hash, report.refunded, report.refund_reason),
            (None, None, None)
        );
    }

    #[test]
    fn only_plain_words_are_sent_back() {
        assert!(status_path("t1abc").unwrap().ends_with("=t1abc"));
        assert!(status_path("a&b=1").is_err());
        assert!(status_path("").is_err());
        assert!(submit_body("t1abc", "0xab").is_ok());
        assert!(submit_body("t1abc", "a b").is_err());
    }
}
