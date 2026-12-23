# zec-swap

Rules for swapping between coins on BNB Chain (USDT, USDC, BNB) and native ZEC
through the NEAR Intents 1Click service.

The crate is pure: no network, no clock, no randomness. The caller sends the
HTTP requests, passes in the time and stores the records. The crate decides
what may be asked for, what may be believed in an answer and how an order moves
from one state to the next. It holds no keys and builds no transaction.

It builds for native targets and `wasm32-unknown-unknown`. Rust 1.88.

## What it does

- `address`: Zcash mainnet addresses. `t1`, `t3`, `tex1` (payout only) and
  `u1` unified addresses with an Orchard receiver. A unified address is
  narrowed: what goes to the service holds the Orchard receiver alone, so there
  is one possible payout.
- `amount`: decimal text to smallest units and back, without floats.
- `quote`: the body of `POST /v0/quote` and every check of the answer. The
  signature is verified first; then the echo of the request, the fee entries
  against fixed caps, the amounts and, for an order, the deposit address.
  ZEC paid in by hand is quoted as `FLEX_INPUT`, so a payment short by up to
  the slippage is still accepted, and swapped if the least amount out can still
  be met.
- `signature`: the service's Ed25519 signature over a quote.
- `status`: `GET /v0/status` and the body of `POST /v0/deposit/submit`.
- `uri`: the `zcash:` link for a QR code (ZIP-321).
- `order`: the stored record, its forward-only states and the rules for the
  list of orders.

## Example

```rust,no_run
use zec_swap::{address, amount, order, quote, signature, Direction};

fn main() -> Result<(), zec_swap::Error> {
    let now = 1_800_000_000; // seconds since 1970, from your clock
    let zec = address::parse_for("t1V9mnyk5Z5cTNMCkLbaDwSskgJZucTLdgW", Direction::FromZec)?;
    let coin = quote::Coin {
        asset_id: "nep141:bnb-0x55d398326f99059ff775485246999027b3197955.omdep.near".into(),
        decimals: 18,
        contract: Some("0x55d398326f99059fF775485246999027B3197955".into()),
    };
    let no_fee = quote::Fee {
        recipient: String::new(),
        asked_bps: 0,
        shown_bps: 0,
        cap_bps: 500,
        service_allowance_bps: 25,
    };
    let request = quote::Request::new(
        Direction::FromZec,
        coin,
        amount::parse("0.2", amount::ZEC_DECIMALS)?,
        &zec.sent,
        "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed",
        no_fee,
        &quote::deadline(Direction::FromZec, now),
    )?;

    // 1. A price.
    let body = request.body(quote::Stage::Price);
    let (status, answer) = post("https://1click.chaindefuser.com/v0/quote", &body);
    let price = request.read_answer(status, &answer, signature::MANAGER_KEY, quote::Stage::Price)?;

    // 2. The owner agrees to it; the order is held to what was shown.
    let stage = quote::Stage::Order(quote::Agreed {
        floor: price.floor,
        tint_fee_off: price.tint_fee_off,
    });
    let mut orders = Vec::new();
    order::can_add(&orders, request.direction(), "wallet-1", now)?;
    let (status, answer) = post("https://1click.chaindefuser.com/v0/quote", &request.body(stage));
    let checked = request.read_answer(status, &answer, signature::MANAGER_KEY, stage)?;
    let new = order::Order::new(&request, &checked, "USDT", &zec.shown, now, "wallet-1")?;
    // 3. Store the list BEFORE showing the address.
    order::add(&mut orders, new, now)?;
    Ok(())
}

# fn post(_url: &str, _body: &str) -> (u16, String) {
#     (503, String::new())
# }
```

## Limits

- Mainnet only. Sapling (`zs1`, Sapling-only unified), revision 2 (`zu1`,
  `tu1`) and testnet addresses are refused.
- The Orchard and Sapling receivers of a unified address are checked for their
  length, not for being points of their curve.
- What a `t1`, `t3` or `tex1` address receives is public. The narrowing decides
  which receiver is paid; it does not make the exchange or the service see less.
- In a price-only answer the time estimate is not signed.
- Status answers are not signed by the service. They are for showing and
  following an order; never pay because of one.
- An order with nothing seen is over only after a status answer had once its
  window has closed, so `apply` takes the time the answer was had.
- The signed fields, the signing key and the hashing steps are those of
  `verifyQuoteSignature` in NEAR's `one-click-sdk-typescript` (ISC; its notice is
  in `LICENSE-ONE-CLICK-SDK`). If the service changes them, every quote is
  refused until this crate follows. The echoed `appFees` are not signed, so fees
  are held to fixed caps.
- `FLEX_INPUT` was checked against price-only answers.

## Test data

- `tests/vectors/unified_address.json`, `zip_0320.json` and `f4jumble.json` are
  from <https://github.com/zcash/zcash-test-vectors>, licensed MIT OR
  Apache-2.0.
- The `t3` address of the tests is from ZIP-214, the EVM addresses are the
  examples of EIP-55.
- `tests/fixtures/*.json` are price-only answers of the service of 2026-12-23,
  asked with those published addresses.

## Licence

MIT or Apache-2.0, at your choice: `LICENSE-MIT`, `LICENSE-APACHE`.
The signature check follows NEAR's ISC-licensed SDK: `LICENSE-ONE-CLICK-SDK`.
