//! Why something was refused. Every case has a stable code that screens
//! have words for.

use std::fmt;

/// A refusal. [`Error::code`] is stable; [`Error::message`] adds the detail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// A Zcash address was not accepted; the value is the whole code.
    Address(&'static str),
    /// An amount could not be read; the value is the whole code.
    Amount(&'static str),
    /// Something the caller gave does not fit (a coin, a fee, a hash).
    Input(&'static str),
    /// An answer of the service failed one of the checks; the value names
    /// which one.
    Rejected(&'static str),
    /// The order promises less than the price that was shown.
    PriceMoved,
    /// The amount is under the service's minimum in dollars.
    BelowMinUsd(String),
    /// The amount is under what the bridge takes, in the smallest units of
    /// the coin given.
    BelowMinUnits(u128),
    /// The service refused the request; the text is its own words.
    Refused(String),
    /// The service could not answer.
    Unavailable(String),
    /// There are already as many unfinished orders as may be followed.
    TooManyOrders,
}

impl Error {
    /// The stable code.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Address(code) | Error::Amount(code) => code,
            Error::Input(_) => "zec_input",
            Error::Rejected(_) => "zec_rejected",
            Error::PriceMoved => "zec_price_moved",
            Error::BelowMinUsd(_) | Error::BelowMinUnits(_) => "zec_below_min",
            Error::Refused(_) => "zec_refused",
            Error::Unavailable(_) => "zec_unavailable",
            Error::TooManyOrders => "zec_too_many_orders",
        }
    }

    /// The code, followed by `: detail` where there is one, such as
    /// `zec_rejected: fee` or `zec_below_min: units:132000`.
    pub fn message(&self) -> String {
        let code = self.code();
        match self {
            Error::Input(detail) | Error::Rejected(detail) => format!("{code}: {detail}"),
            Error::BelowMinUsd(usd) => format!("{code}: usd:{usd}"),
            Error::BelowMinUnits(units) => format!("{code}: units:{units}"),
            Error::Refused(text) | Error::Unavailable(text) => format!("{code}: {text}"),
            Error::Address(_) | Error::Amount(_) | Error::PriceMoved | Error::TooManyOrders => {
                code.to_owned()
            }
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.message())
    }
}

impl std::error::Error for Error {}
