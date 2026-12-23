//! The stored record of an order and the rules that move it. The caller
//! keeps the list, writes it down before an address is shown or paid, and
//! passes the time in as seconds since 1970.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::address;
use crate::quote::{Checked, Direction, Request};
use crate::status::{Report, State};
use crate::{time, Error};

/// How long before the address closes a hand-made payment is no longer
/// invited: ZEC takes its blocks to arrive.
pub const PAY_MARGIN_SECS: u64 = 45 * 60;
/// How long an address paid from the wallet has to stay open at the least:
/// the owner's confirmation and the payment itself come after the order.
pub const LEAST_OPEN_SECS: u64 = 10 * 60;
/// How long an order that was never seen paid is still followed.
pub const FOLLOW_SECS: u64 = 7 * 24 * 3600;
/// How far the device's clock may be from the service's before the times of
/// an order are not measured by it.
pub const MAX_CLOCK_SKEW_SECS: u64 = 5 * 60;
/// How many unfinished orders paid in ZEC may be followed at once.
pub const MAX_UNFINISHED_FROM_ZEC: usize = 5;
/// How many finished orders are kept.
pub const MAX_FINISHED: usize = 20;

/// An amount of smallest units, written as text so that no reader of the
/// record rounds it.
mod units {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(units: &u128, out: S) -> Result<S::Ok, S::Error> {
        out.serialize_str(&units.to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<u128, D::Error> {
        let text = String::deserialize(input)?;
        crate::amount::whole(&text).ok_or_else(|| serde::de::Error::custom("not an amount"))
    }
}

/// One order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Order {
    /// What the order is called here: its deposit address.
    pub id: String,
    /// Which way it goes.
    pub direction: Direction,
    /// The name of the coin of BNB Chain.
    pub coin: String,
    /// Its decimal places.
    pub coin_decimals: u8,
    /// What is to be paid, in the coin paid.
    #[serde(with = "units")]
    pub amount_in: u128,
    /// What was expected out, in the coin received.
    #[serde(with = "units")]
    pub expected_out: u128,
    /// The least promised out.
    #[serde(with = "units")]
    pub min_out: u128,
    /// The least payment that is still accepted.
    #[serde(with = "units")]
    pub min_in: u128,
    /// The Zcash address as the owner gave it.
    pub zec_address_shown: String,
    /// The Zcash address the service was given.
    pub zec_address_sent: String,
    /// The wallet's own address on BNB Chain.
    pub own_address: String,
    /// Where to pay.
    pub deposit: String,
    /// When the address closes.
    pub deadline: u64,
    /// ZEC paid in only: after this the address is no longer invited to be
    /// paid.
    pub pay_by: Option<u64>,
    /// When the order was made.
    pub created: u64,
    /// Where it stands.
    pub state: State,
    /// The payment, once known.
    pub pay_hash: Option<String>,
    /// The payout, once done.
    pub payout_hash: Option<String>,
    /// How much was sent back, as a decimal in the coin paid.
    pub refunded: Option<String>,
    /// The service's word for why it was sent back.
    #[serde(default)]
    pub refund_reason: Option<String>,
    /// How much the service says it paid out, as a decimal in the coin
    /// received. The estimate above is never a stand-in for it.
    #[serde(default)]
    pub paid_out: Option<String>,
    /// Whether the service answered about the order after its window closed.
    /// Without that, time alone says nothing about money: a payment made
    /// while nobody was looking would be taken for none.
    #[serde(default)]
    pub checked_closed: bool,
    /// The latest time the service gave in an answer about the order, zero
    /// before any. A device clock behind it was set back.
    #[serde(default)]
    pub seen_at: u64,
    /// Which wallet the order belongs to, as the caller marks it.
    pub wallet_mark: String,
}

impl Order {
    /// The record of an order that passed [`Request::check_reply`].
    /// `zec_shown` is the address as the owner gave it.
    pub fn new(
        request: &Request,
        checked: &Checked,
        coin: &str,
        zec_shown: &str,
        created: u64,
        wallet_mark: &str,
    ) -> Result<Self, Error> {
        let Some(deposit) = checked.deposit.clone() else {
            return Err(Error::Input("price only"));
        };
        if address::parse(zec_shown)?.sent != request.zec_address() {
            return Err(Error::Input("address"));
        }
        // ZEC is paid by hand against a time told by this clock: it has to
        // agree with the signed time of the quote.
        if request.direction() == Direction::FromZec
            && checked
                .quoted_at
                .is_none_or(|at| at.abs_diff(created) > MAX_CLOCK_SKEW_SECS)
        {
            return Err(Error::Rejected("clock"));
        }
        let asked = time::parse(request.deadline()).ok_or(Error::Input("deadline"))?;
        let deadline = checked.deadline.unwrap_or(asked);
        let pay_by = match request.direction() {
            Direction::ToZec => {
                // Paid at once, but never to an address about to close.
                let closes = checked.inactive_at.map_or(deadline, |at| at.min(deadline));
                if closes <= created.saturating_add(LEAST_OPEN_SECS) {
                    return Err(Error::Rejected("terms"));
                }
                None
            }
            Direction::FromZec => {
                // The service answers with later times than the one asked
                // for, yet it is the asked one its refunds go by: the
                // earliest of the three closes the payment.
                let closes = checked
                    .inactive_at
                    .map_or(deadline, |at| at.min(deadline))
                    .min(asked);
                let pay_by = closes
                    .checked_sub(PAY_MARGIN_SECS)
                    .filter(|pay_by| *pay_by > created)
                    // Too little time left to invite a payment at all.
                    .ok_or(Error::Rejected("terms"))?;
                Some(pay_by)
            }
        };
        Ok(Order {
            id: deposit.clone(),
            direction: request.direction(),
            coin: coin.to_owned(),
            coin_decimals: request.coin().decimals,
            amount_in: checked.amount_in,
            expected_out: checked.out,
            min_out: checked.min_out,
            min_in: checked.min_in,
            zec_address_shown: zec_shown.trim().to_owned(),
            zec_address_sent: request.zec_address().to_owned(),
            own_address: request.own_address().to_owned(),
            deposit,
            deadline,
            pay_by,
            created,
            state: State::Awaiting,
            pay_hash: None,
            payout_hash: None,
            refunded: None,
            refund_reason: None,
            paid_out: None,
            checked_closed: false,
            seen_at: 0,
            wallet_mark: wallet_mark.to_owned(),
        })
    }

    /// Moves an order with nothing seen to expired once its deadline passed.
    /// A clock that was ahead and was set right takes the order back. Says
    /// whether anything changed.
    pub fn tick(&mut self, now: u64) -> bool {
        let next = match self.state {
            State::Awaiting if now > self.deadline => State::Expired,
            State::Expired if now <= self.deadline => State::Awaiting,
            _ => return false,
        };
        self.state = next;
        true
    }

    /// Takes in an answer about the order. The state only moves forward, but
    /// for a word not known here: a later "nothing seen" takes its place.
    /// Says whether anything changed. `now` is when the answer was had.
    pub fn apply(&mut self, report: &Report, now: u64) -> bool {
        let before = self.clone();
        let clock_agrees = report
            .served_at
            .is_none_or(|at| at.abs_diff(now) <= MAX_CLOCK_SKEW_SECS);
        let money_named = report.origin_hash.is_some() || report.deposited.is_some();
        if clock_agrees && !money_named && self.window_closed(now) {
            self.checked_closed = true;
        }
        let known_again = self.state == State::Unknown
            && report.state == State::Awaiting
            && self.pay_hash.is_none()
            && !money_named;
        if known_again || report.state.rank() > self.state.rank() {
            self.state = report.state;
        }
        if self.pay_hash.is_none() {
            self.pay_hash.clone_from(&report.origin_hash);
        }
        if self.state == State::Done && report.state == State::Done {
            if self.payout_hash.is_none() {
                self.payout_hash.clone_from(&report.payout_hash);
            }
            if report.paid_out.is_some() {
                self.paid_out.clone_from(&report.paid_out);
            }
        }
        if self.state == State::Refunded && report.state == State::Refunded {
            if report.refunded.is_some() {
                self.refunded.clone_from(&report.refunded);
            }
            if report.refund_reason.is_some() {
                self.refund_reason.clone_from(&report.refund_reason);
            }
        }
        let changed = *self != before;
        // Kept apart from "changed": every answer carries a later time.
        self.seen_at = self.seen_at.max(report.served_at.unwrap_or(0));
        changed
    }

    /// Records the wallet's own payment on BNB Chain. The same hash again
    /// changes nothing; another one is refused.
    pub fn paid(&mut self, hash: &str) -> Result<(), Error> {
        if self.direction != Direction::ToZec
            || hash.is_empty()
            || hash.len() > 128
            || !hash.bytes().all(|byte| byte.is_ascii_alphanumeric())
        {
            return Err(Error::Input("hash"));
        }
        match &self.pay_hash {
            Some(known) if !known.eq_ignore_ascii_case(hash) => Err(Error::Input("paid")),
            _ => {
                self.pay_hash = Some(hash.to_owned());
                Ok(())
            }
        }
    }

    /// Whether the deposit address may still be shown as something to pay,
    /// with its QR code. Only for ZEC paid in by hand.
    pub fn may_show_payment(&self, now: u64) -> bool {
        self.state == State::Awaiting
            && self.pay_by.is_some_and(|pay_by| now < pay_by)
            && now.saturating_add(MAX_CLOCK_SKEW_SECS) >= self.created.max(self.seen_at)
    }

    fn window_closed(&self, now: u64) -> bool {
        now > self
            .pay_by
            .unwrap_or(self.deadline)
            .saturating_add(FOLLOW_SECS)
    }

    /// Whether nothing more is expected. An order with money seen is never
    /// finished by time alone, and one with nothing seen only after the
    /// service said so once its window had closed.
    pub fn finished(&self, now: u64) -> bool {
        match self.state {
            State::Done | State::Refunded | State::Failed => true,
            State::Awaiting | State::Expired | State::Unknown => {
                self.pay_hash.is_none() && self.checked_closed && self.window_closed(now)
            }
            State::Incomplete | State::Pending => false,
        }
    }

    /// Whether the service is still to be asked about it. A failed order may
    /// yet be refunded, so it is asked for a while longer.
    pub fn followed(&self, now: u64) -> bool {
        !self.finished(now) || (self.state == State::Failed && !self.window_closed(now))
    }
}

/// Whether another order of this direction may be made for the wallet marked
/// `wallet_mark`; to be asked before the service is. The limit is each
/// wallet's own: one cannot clear another's list, so it must not fill it.
pub fn can_add(
    orders: &[Order],
    direction: Direction,
    wallet_mark: &str,
    now: u64,
) -> Result<(), Error> {
    let unfinished = orders
        .iter()
        .filter(|order| {
            order.wallet_mark == wallet_mark
                && order.direction == Direction::FromZec
                && !order.finished(now)
        })
        .count();
    if direction == Direction::FromZec && unfinished >= MAX_UNFINISHED_FROM_ZEC {
        return Err(Error::TooManyOrders);
    }
    Ok(())
}

/// Adds an order. No unfinished order is dropped or overwritten; the oldest
/// finished ones of its wallet beyond [`MAX_FINISHED`] are let go.
pub fn add(orders: &mut Vec<Order>, order: Order, now: u64) -> Result<(), Error> {
    if orders
        .iter()
        .any(|known| known.id == order.id || known.deposit == order.deposit)
    {
        return Err(Error::Input("duplicate"));
    }
    can_add(orders, order.direction, &order.wallet_mark, now)?;
    orders.push(order);
    prune(orders, now);
    Ok(())
}

/// Lets go of the oldest finished orders beyond [`MAX_FINISHED`] per wallet.
pub fn prune(orders: &mut Vec<Order>, now: u64) {
    let mut finished: BTreeMap<String, usize> = BTreeMap::new();
    for order in orders.iter().filter(|order| order.finished(now)) {
        let count = finished.entry(order.wallet_mark.clone()).or_default();
        *count = count.saturating_add(1);
    }
    let mut excess: BTreeMap<String, usize> = finished
        .into_iter()
        .map(|(mark, count)| (mark, count.saturating_sub(MAX_FINISHED)))
        .collect();
    // The list is in the order of making, so the first met are the oldest.
    orders.retain(|order| {
        let finished = order.finished(now);
        match excess.get_mut(&order.wallet_mark) {
            Some(left) if finished && *left > 0 => {
                *left = left.saturating_sub(1);
                false
            }
            _ => true,
        }
    });
}

/// Removes an order at the owner's wish: a finished one, or one the wallet was
/// to pay itself and never did. ZEC is paid in from elsewhere, so nothing here
/// can say it was not sent: such an order stays until it is over.
pub fn forget(orders: &mut Vec<Order>, id: &str, now: u64) -> Result<(), Error> {
    let at = orders
        .iter()
        .position(|order| order.id == id)
        .ok_or(Error::Input("unknown order"))?;
    let may = orders.get(at).is_some_and(|order| {
        order.finished(now)
            || (order.direction == Direction::ToZec
                && order.pay_hash.is_none()
                && matches!(order.state, State::Awaiting | State::Expired))
    });
    if !may {
        return Err(Error::Input("unfinished"));
    }
    orders.remove(at);
    Ok(())
}

#[cfg(test)]
mod tests;
