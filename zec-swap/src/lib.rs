//! Rules for swapping between coins on BNB Chain and native ZEC through the
//! NEAR Intents 1Click service.
//!
//! The crate is pure: it has no network, no clock and no randomness. The
//! caller sends the requests, passes in the time, and keeps the records.
//! What is decided here is what may be asked for, what may be believed in an
//! answer, and how an order moves from one state to the next.
//!
//! * [`address`]: Zcash mainnet addresses, including the narrowing of a
//!   unified address to its Orchard receiver.
//! * [`amount`]: decimal text and smallest units, never a float.
//! * [`quote`]: the body of a request and the checks of the answer.
//! * [`signature`]: the service's signature over a quote.
//! * [`status`]: where an order stands.
//! * [`uri`]: the payment link behind a QR code.
//! * [`order`]: the stored record of an order and its state machine.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::arithmetic_side_effects
    )
)]

pub mod address;
pub mod amount;
mod error;
mod evm;
pub mod order;
pub mod quote;
pub mod signature;
pub mod status;
mod time;
pub mod uri;

pub use address::{Address, Kind};
pub use error::Error;
pub use quote::Direction;
pub use time::iso;

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
