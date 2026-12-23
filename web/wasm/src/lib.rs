//! What the demo page calls. Errors are thrown as the crate's own messages,
//! `code` or `code: detail`.

use wasm_bindgen::prelude::wasm_bindgen;
use zec_swap_demo::{address_json, direction, PriceRequest};

fn text(error: zec_swap::Error) -> String {
    error.message()
}

/// Checks a Zcash address for a direction; gives JSON.
#[wasm_bindgen]
pub fn check_address(input: &str, way: &str) -> Result<String, String> {
    address_json(input, direction(way).map_err(text)?).map_err(text)
}

/// A request for a price; it cannot create an order.
#[wasm_bindgen]
pub struct Price(PriceRequest);

#[wasm_bindgen]
impl Price {
    /// `now` is `Date.now() / 1000`.
    #[wasm_bindgen(constructor)]
    pub fn new(
        way: &str,
        coin: &str,
        amount: &str,
        zec_address: &str,
        own_address: &str,
        now: f64,
    ) -> Result<Price, String> {
        let way = direction(way).map_err(text)?;
        // A float cast saturates, so a broken clock gives a refused deadline
        // and not a wrapped one.
        PriceRequest::new(way, coin, amount, zec_address, own_address, now as u64)
            .map(Price)
            .map_err(text)
    }

    /// The body of `POST /v0/quote`.
    pub fn body(&self) -> String {
        self.0.body()
    }

    /// Holds the coin against the body of `GET /v0/tokens`.
    pub fn check_tokens(&self, body: &str) -> Result<(), String> {
        self.0.check_tokens(body).map_err(text)
    }

    /// Checks the signed answer; gives its figures as JSON.
    pub fn read(&self, status: u16, body: &str) -> Result<String, String> {
        self.0
            .read(status, body)
            .map_err(|error| self.0.explain(&error))
    }
}
