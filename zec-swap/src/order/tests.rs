use super::*;
use crate::quote::tests::{answer, request, NOW, T1};
use crate::quote::{floor_of, Agreed, Stage};
use crate::signature::testing;

fn made(direction: Direction, id: u32) -> Order {
    let request = request(direction);
    let stage = Stage::Order(Agreed {
        floor: floor_of(990_000),
        tint_fee_off: false,
    });
    let mut reply = answer(&request, stage);
    testing::sign(&mut reply);
    let checked = request
        .check_reply(&reply.to_string(), &testing::public(), stage)
        .unwrap();
    let mut order = Order::new(&request, &checked, "USDT", T1, NOW, "mark").unwrap();
    order.id = format!("{}{id}", order.id);
    order.deposit.clone_from(&order.id);
    order
}

fn said(state: State) -> Report {
    Report {
        state,
        origin_hash: Some("origin".to_owned()),
        payout_hash: Some("payout".to_owned()),
        deposited: None,
        refunded: Some("0.1".to_owned()),
        refund_reason: Some("PARTIAL_DEPOSIT".to_owned()),
        paid_out: Some("1.49".to_owned()),
        served_at: None,
    }
}

#[test]
fn a_payment_by_hand_stops_being_invited_before_the_address_closes() {
    let order = made(Direction::FromZec, 0);
    assert_eq!(order.deadline, NOW + 4 * 3600);
    assert_eq!(order.pay_by, Some(NOW + 4 * 3600 - PAY_MARGIN_SECS));
    assert!(order.may_show_payment(NOW));
    assert!(!order.may_show_payment(order.deadline - PAY_MARGIN_SECS));
    let paid_here = made(Direction::ToZec, 0);
    assert_eq!(paid_here.pay_by, None);
    assert!(!paid_here.may_show_payment(NOW));
}

#[test]
fn later_times_of_the_service_do_not_lengthen_the_time_to_pay() {
    // Seen live: the answer closes the address three days after the time
    // asked for.
    let request = request(Direction::FromZec);
    let stage = Stage::Order(Agreed {
        floor: floor_of(990_000),
        tint_fee_off: false,
    });
    let later = NOW + 4 * 3600 + 3 * 24 * 3600;
    let mut reply = answer(&request, stage);
    reply["quote"]["deadline"] = serde_json::json!(time::iso(later));
    reply["quote"]["timeWhenInactive"] = serde_json::json!(time::iso(later));
    testing::sign(&mut reply);
    let checked = request
        .check_reply(&reply.to_string(), &testing::public(), stage)
        .unwrap();
    let mut order = Order::new(&request, &checked, "USDT", T1, NOW, "m").unwrap();
    let pay_by = NOW + 4 * 3600 - PAY_MARGIN_SECS;
    assert_eq!(order.pay_by, Some(pay_by));
    assert!(order.may_show_payment(pay_by - 1));
    assert!(!order.may_show_payment(pay_by));
    // The address itself stays known for as long as the service has it, and
    // the order is followed past that.
    assert_eq!(order.deadline, later);
    assert!(!order.tick(later));
    order.apply(&nothing(State::Awaiting, Some(later)), later);
    assert!(!order.finished(later));
    assert!(order.followed(later));
}

#[test]
fn an_address_about_to_close_is_not_paid_from_the_wallet() {
    let request = request(Direction::ToZec);
    let stage = Stage::Order(Agreed {
        floor: floor_of(990_000),
        tint_fee_off: false,
    });
    let made = |deadline: u64, inactive: u64| {
        let mut reply = answer(&request, stage);
        reply["quote"]["deadline"] = serde_json::json!(time::iso(deadline));
        reply["quote"]["timeWhenInactive"] = serde_json::json!(time::iso(inactive));
        testing::sign(&mut reply);
        let checked = request
            .check_reply(&reply.to_string(), &testing::public(), stage)
            .unwrap();
        Order::new(&request, &checked, "USDT", T1, NOW, "m").map(|order| order.pay_by)
    };
    let open = NOW + LEAST_OPEN_SECS + 1;
    assert_eq!(made(open, open), Ok(None));
    for (deadline, inactive) in [
        (open - 1, open),
        (open, open - 1),
        (NOW - 1, NOW - 1),
        (978_307_200, 978_307_200),
    ] {
        assert_eq!(
            made(deadline, inactive),
            Err(Error::Rejected("terms")),
            "{deadline} {inactive}"
        );
    }
}

#[test]
fn too_little_time_to_pay_or_a_price_only_is_no_order() {
    let request = request(Direction::FromZec);
    let stage = Stage::Order(Agreed {
        floor: 1,
        tint_fee_off: false,
    });
    let mut reply = answer(&request, stage);
    reply["quote"]["timeWhenInactive"] = serde_json::json!(time::iso(NOW + PAY_MARGIN_SECS));
    testing::sign(&mut reply);
    let mut checked = request
        .check_reply(&reply.to_string(), &testing::public(), stage)
        .unwrap();
    assert_eq!(
        Order::new(&request, &checked, "USDT", T1, NOW, "m"),
        Err(Error::Rejected("terms"))
    );
    checked.inactive_at = None;
    assert!(Order::new(&request, &checked, "USDT", T1, NOW, "m").is_ok());
    assert!(Order::new(
        &request,
        &checked,
        "USDT",
        "t3LmX1cxWPPPqL4TZHx42HU3U5ghbFjRiif",
        NOW,
        "m"
    )
    .is_err());
    checked.deposit = None;
    assert!(Order::new(&request, &checked, "USDT", T1, NOW, "m").is_err());
}

#[test]
fn states_only_move_forward() {
    let all = [
        State::Awaiting,
        State::Expired,
        State::Unknown,
        State::Incomplete,
        State::Pending,
        State::Failed,
        State::Refunded,
        State::Done,
    ];
    for from in all {
        for to in all {
            let mut order = made(Direction::FromZec, 0);
            order.state = from;
            order.apply(&said(to), NOW);
            let expected = if to.rank() > from.rank() { to } else { from };
            assert_eq!(order.state, expected, "{from:?} {to:?}");
        }
    }
    let mut order = made(Direction::FromZec, 0);
    assert!(order.apply(&said(State::Done), NOW));
    assert!(!order.apply(&said(State::Done), NOW));
    assert!(!order.apply(&said(State::Awaiting), NOW));
    assert!(!order.apply(&said(State::Refunded), NOW));
    assert_eq!(order.pay_hash.as_deref(), Some("origin"));
    assert_eq!(order.payout_hash.as_deref(), Some("payout"));
    assert_eq!(order.refunded, None);
    let mut order = made(Direction::FromZec, 0);
    assert!(order.apply(&said(State::Refunded), NOW));
    assert_eq!(order.refunded.as_deref(), Some("0.1"));
    assert_eq!(order.payout_hash, None);
}

#[test]
fn an_expired_order_can_still_be_paid_out() {
    let mut order = made(Direction::FromZec, 0);
    assert!(!order.tick(order.deadline));
    assert!(order.tick(order.deadline + 1));
    assert_eq!(order.state, State::Expired);
    assert!(!order.apply(
        &Report {
            state: State::Awaiting,
            origin_hash: None,
            ..said(State::Awaiting)
        },
        NOW
    ));
    order.apply(&said(State::Done), NOW);
    assert_eq!(order.state, State::Done);
}

#[test]
fn following_ends_a_week_after_an_order_nobody_paid() {
    let mut order = made(Direction::FromZec, 0);
    let end = order.pay_by.unwrap() + FOLLOW_SECS;
    let nothing = Report {
        state: State::Awaiting,
        origin_hash: None,
        ..said(State::Awaiting)
    };
    // Nobody was there for weeks: time alone does not end it.
    order.apply(&nothing, end);
    order.tick(end + 100 * FOLLOW_SECS);
    assert!(!order.finished(end + 100 * FOLLOW_SECS));
    assert!(order.followed(end + 100 * FOLLOW_SECS));
    let mut orders = vec![order.clone()];
    assert_eq!(
        forget(&mut orders, &order.id, end + 100 * FOLLOW_SECS),
        Err(Error::Input("unfinished"))
    );
    // It was paid after all, and the late question finds that out.
    let mut late = order.clone();
    late.apply(&said(State::Done), end + 100 * FOLLOW_SECS);
    assert_eq!(late.state, State::Done);
    assert_eq!(late.paid_out.as_deref(), Some("1.49"));
    // One answer after the window closed with nothing seen ends it.
    order.apply(&nothing, end + 1);
    assert!(order.finished(end + 1) && !order.followed(end + 1));
    assert!(!order.finished(end));
    for state in [State::Pending, State::Incomplete] {
        let mut held = order.clone();
        held.state = state;
        assert!(!held.finished(end + 1_000_000), "{state:?}");
    }
    let mut failed = order.clone();
    failed.state = State::Failed;
    assert!(failed.finished(NOW) && failed.followed(NOW) && !failed.followed(end + 1));
    let mut paid = made(Direction::ToZec, 1);
    paid.paid("0xab12").unwrap();
    assert!(!paid.finished(NOW + 100 * FOLLOW_SECS));
}

/// A report that names no money, answered at `served`.
fn nothing(state: State, served: Option<u64>) -> Report {
    Report {
        state,
        origin_hash: None,
        payout_hash: None,
        deposited: None,
        refunded: None,
        refund_reason: None,
        paid_out: None,
        served_at: served,
    }
}

#[test]
fn an_unknown_word_does_not_freeze_an_order() {
    let mut order = made(Direction::FromZec, 0);
    order.apply(&nothing(State::Unknown, None), NOW + 60);
    assert!(!order.may_show_payment(NOW + 60));
    assert!(order.apply(&nothing(State::Awaiting, None), NOW + 120));
    assert!(order.may_show_payment(NOW + 120));
    // A word that stays unknown, with nothing ever seen, ends like silence.
    let end = order.pay_by.unwrap() + FOLLOW_SECS + 1;
    let mut orders: Vec<Order> = (0..5).map(|id| made(Direction::FromZec, id)).collect();
    for order in &mut orders {
        order.apply(&nothing(State::Unknown, Some(end)), end);
        assert!(order.finished(end));
    }
    assert_eq!(can_add(&orders, Direction::FromZec, "mark", end), Ok(()));
    let id = orders[0].id.clone();
    assert_eq!(forget(&mut orders, &id, end), Ok(()));
    // One with money seen stays.
    let mut seen = made(Direction::FromZec, 7);
    seen.apply(&said(State::Unknown), end);
    seen.apply(&nothing(State::Awaiting, None), end);
    assert_eq!(seen.state, State::Unknown);
    assert!(!seen.finished(end));
}

#[test]
fn a_device_clock_far_from_the_quote_makes_no_order_to_pay_by_hand() {
    let request = request(Direction::FromZec);
    let stage = Stage::Order(Agreed {
        floor: floor_of(990_000),
        tint_fee_off: false,
    });
    let mut reply = answer(&request, stage);
    testing::sign(&mut reply);
    let checked = request
        .check_reply(&reply.to_string(), &testing::public(), stage)
        .unwrap();
    for off in [NOW - 3 * 3600, NOW + 8 * 24 * 3600] {
        assert_eq!(
            Order::new(&request, &checked, "USDT", T1, off, "m"),
            Err(Error::Rejected("clock"))
        );
    }
    assert!(Order::new(
        &request,
        &checked,
        "USDT",
        T1,
        NOW + MAX_CLOCK_SKEW_SECS,
        "m"
    )
    .is_ok());
}

#[test]
fn a_clock_set_back_after_the_order_hides_the_address() {
    let mut order = made(Direction::FromZec, 0);
    // Set back to before the order was made: no answer is needed to see it.
    assert!(!order.may_show_payment(NOW - 3600));
    // Set back by three hours two hours after the address closed.
    let real = order.pay_by.unwrap() + 2 * 3600;
    let device = real - 3 * 3600;
    assert!(order.may_show_payment(device));
    order.apply(&nothing(State::Awaiting, Some(real)), device);
    assert!(!order.may_show_payment(device));
}

#[test]
fn a_clock_ahead_neither_ends_an_order_nor_expires_it_for_good() {
    let mut order = made(Direction::FromZec, 0);
    let ahead = NOW + 8 * 24 * 3600;
    order.apply(&nothing(State::Awaiting, Some(NOW + 60)), ahead);
    order.tick(ahead);
    assert!(!order.finished(ahead));
    let mut orders = vec![order.clone()];
    assert_eq!(
        forget(&mut orders, &order.id, ahead),
        Err(Error::Input("unfinished"))
    );
    order.tick(NOW + 120);
    assert_eq!(order.state, State::Awaiting);
    assert!(order.may_show_payment(NOW + 120));
}

#[test]
fn the_payment_hash_is_recorded_once() {
    let mut order = made(Direction::ToZec, 0);
    assert!(order.paid("").is_err());
    assert!(order.paid("a b").is_err());
    order.paid("0xAB").unwrap();
    order.paid("0xab").unwrap();
    assert_eq!(order.paid("0xcd"), Err(Error::Input("paid")));
    assert!(made(Direction::FromZec, 0).paid("0xab").is_err());
}

#[test]
fn unfinished_orders_are_never_dropped_and_are_limited() {
    let mut orders = Vec::new();
    for id in 0..5 {
        add(&mut orders, made(Direction::FromZec, id), NOW).unwrap();
    }
    assert_eq!(
        add(&mut orders, made(Direction::FromZec, 5), NOW),
        Err(Error::TooManyOrders)
    );
    assert_eq!(can_add(&orders, Direction::ToZec, "mark", NOW), Ok(()));
    // Another wallet's full list is no reason to refuse this one.
    assert_eq!(can_add(&orders, Direction::FromZec, "other", NOW), Ok(()));
    assert_eq!(
        add(&mut orders, made(Direction::FromZec, 0), NOW),
        Err(Error::Input("duplicate"))
    );
    for id in 10..40 {
        let mut order = made(Direction::ToZec, id);
        order.state = State::Done;
        add(&mut orders, order, NOW).unwrap();
    }
    assert_eq!(orders.len(), 5 + MAX_FINISHED);
    assert!(orders
        .iter()
        .take(5)
        .all(|order| order.state == State::Awaiting));
    assert_eq!(orders[5].id, made(Direction::ToZec, 20).id);
    // Another wallet's finished orders push none of these out.
    for id in 50..80 {
        let mut order = made(Direction::ToZec, id);
        order.state = State::Done;
        order.wallet_mark = "other".to_owned();
        add(&mut orders, order, NOW).unwrap();
    }
    assert_eq!(orders.len(), 5 + 2 * MAX_FINISHED);
    assert_eq!(orders[5].id, made(Direction::ToZec, 20).id);
}

#[test]
fn only_finished_or_unpaid_orders_can_be_forgotten() {
    let mut orders = vec![made(Direction::FromZec, 0), made(Direction::ToZec, 1)];
    orders[1].paid("0xab").unwrap();
    let (first, second) = (orders[0].id.clone(), orders[1].id.clone());
    assert_eq!(
        forget(&mut orders, &second, NOW),
        Err(Error::Input("unfinished"))
    );
    orders[1].state = State::Done;
    forget(&mut orders, &second, NOW).unwrap();
    // ZEC paid in by hand may be on its way: nothing here can tell.
    assert_eq!(
        forget(&mut orders, &first, NOW),
        Err(Error::Input("unfinished"))
    );
    orders[0].state = State::Refunded;
    forget(&mut orders, &first, NOW).unwrap();
    // The wallet's own payment that was never made can be taken off.
    let mut unpaid = vec![made(Direction::ToZec, 2)];
    let third = unpaid[0].id.clone();
    forget(&mut unpaid, &third, NOW).unwrap();
    assert!(forget(&mut orders, &first, NOW).is_err());
}

#[test]
fn the_record_is_stored_with_amounts_as_text() {
    let order = made(Direction::ToZec, 0);
    let text = serde_json::to_string(&order).unwrap();
    assert!(
        text.contains("\"amountIn\":\"100000000000000000000\""),
        "{text}"
    );
    assert!(text.contains("\"direction\":\"to_zec\""));
    assert!(text.contains("\"state\":\"awaiting\""));
    assert_eq!(serde_json::from_str::<Order>(&text).unwrap(), order);
    let broken = text.replace("\"100000000000000000000\"", "1e20");
    assert!(serde_json::from_str::<Order>(&broken).is_err());
}
