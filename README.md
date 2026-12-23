# zec-swap

Rules for swapping between coins on BNB Chain (USDT, USDC, BNB) and native ZEC
through the NEAR Intents 1Click service, with a browser demo and a command line
example. Written for the Tint wallet, where the swap is behind a build switch and
not in a released version yet. The wallet itself is not in this repository. The
crate and both examples were written from 23 December 2026. This folder builds on
its own.

![The browser demo showing a price](docs/demo.png)

## Try it in two minutes

You need Rust 1.88 or newer and `curl`. The first build takes longer.

```sh
git clone https://github.com/Piska-Kiska/zec-swap-bnb.git
```

```sh
cd zec-swap-bnb
```

```sh
cargo run -q -p zec-swap-cli -- price from_zec USDT 0.2 t1V9mnyk5Z5cTNMCkLbaDwSskgJZucTLdgW 0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed
```

It prints a live price whose signature was checked. Nothing is ordered or paid.
The addresses are published test data: never send funds to them.

| Folder | What it is |
| --- | --- |
| `zec-swap/` | The crate: addresses, amounts, quote checks, order states. No network, clock or randomness. See its README. |
| `demo/` | The three coins and a price request from typed text, shared by the two examples. |
| `cli/` | Command line example. |
| `web/` | Browser demo: plain HTML, CSS and JavaScript over the crate built to WebAssembly. |

The examples ask for prices only (`"dry": true`). They hold no key, create no
order and move no money.

## Run it

You need Rust 1.88 or newer (with `rustup`), `curl`, and for the web page
Python 3 or any other static file server.

Tests:

```sh
cargo test --workspace
```

Command line:

```sh
cargo run -q -p zec-swap-cli -- address from_zec t1V9mnyk5Z5cTNMCkLbaDwSskgJZucTLdgW
```

```sh
cargo run -q -p zec-swap-cli -- price from_zec USDT 0.2 t1V9mnyk5Z5cTNMCkLbaDwSskgJZucTLdgW 0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed
```

```sh
cargo run -q -p zec-swap-cli -- uri t1V9mnyk5Z5cTNMCkLbaDwSskgJZucTLdgW 0.2
```

The addresses above are published test data. Never send funds to them.

A refusal is printed as a code, such as `zec_amount`, with a detail where there
is one. `web/app.js` has a sentence for each code.

Web demo, once:

```sh
rustup target add wasm32-unknown-unknown
```

```sh
cargo install wasm-bindgen-cli --version 0.2.130 --locked
```

Then build and serve:

```sh
sh web/build.sh
```

```sh
python3 -m http.server 8000 --bind 127.0.0.1 --directory web
```

Open <http://127.0.0.1:8000/>.

`sh check.sh` runs the formatting check, clippy, the tests and the web build
(it needs the web demo tools above, rustfmt, clippy and Node).

## Who sees what

| Who | Sees |
| --- | --- |
| Anyone | NEAR Intents publishes each swap on explorer.near-intents.org: both addresses, amounts and time, searchable by an address or a transaction hash. |
| NEAR Intents (1Click) | Both sides: the Zcash address, the BNB Chain address, amounts, time, IP address. |
| Anyone, on NEAR | The bridge's withdrawal message carries the Zcash address the ZEC is paid to. |
| Anyone, on BNB Chain | The user's address, coin, amount and the other side of the transfer. |
| Anyone, on Zcash, payment to the deposit address | The deposit address is transparent: the amount and the time are public. |
| Anyone, on Zcash, t address | Address, amount, time. |
| Anyone, on Zcash, payout to the Orchard receiver (paid through the Ironwood pool since NU6.3) | Do not count on this payout being hidden: the bridge may encrypt it with a publicly known outgoing viewing key, and then whoever looks for it can read the receiver and the amount. The explorer above lists the same payout. |

The two sides of a swap are publicly linked. This is a swap,
not a way to hide one.

## Limits

- Mainnet only; see `zec-swap/README.md` for the address forms refused.
- 1Click has its own terms and restricted jurisdictions; they apply to whoever
  asks it, the demo included.
- The examples add no fee. Without a partner key the service charges its own,
  which its documentation puts at 0.25%; the answer does not list it separately.

## Licence

MIT or Apache-2.0, at your choice: `LICENSE-MIT`, `LICENSE-APACHE`. The check of
the service's signature follows NEAR's ISC-licensed SDK, whose notice is in
`LICENSE-ONE-CLICK-SDK`.
