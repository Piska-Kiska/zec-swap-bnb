//! The command line example. It sends requests with `curl`, so that the
//! example needs no HTTP library; only prices are ever asked for.

#![forbid(unsafe_code)]

use std::io::Write;
use std::process::{Command, ExitCode, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use zec_swap::{address, amount, uri};
use zec_swap_demo::{address_json, direction, PriceRequest, SERVICE};

const USAGE: &str = "usage:
  zec-swap address <to_zec|from_zec> <zcash address>
  zec-swap uri <t address> <zec amount>
  zec-swap price <to_zec|from_zec> <USDT|USDC|BNB> <amount> <zcash address> <BNB Chain address>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match run(&args) {
        Ok(line) => {
            println!("{line}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[&str]) -> Result<String, String> {
    let text = |error: zec_swap::Error| error.message();
    match args {
        ["address", way, input] => address_json(input, direction(way).map_err(text)?).map_err(text),
        ["uri", to, zec] => {
            let to = address::parse(to).map_err(text)?;
            let zatoshi = amount::parse(zec, amount::ZEC_DECIMALS).map_err(text)?;
            uri::payment_uri(&to.sent, zatoshi).map_err(text)
        }
        ["price", way, coin, amount, zec, own] => {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|error| format!("clock: {error}"))?
                .as_secs();
            let way = direction(way).map_err(text)?;
            let asked = PriceRequest::new(way, coin, amount, zec, own, now).map_err(text)?;
            let (status, tokens) = curl("/v0/tokens", None)?;
            if status != 200 {
                return Err(format!("zec_unavailable: tokens: {status}"));
            }
            asked.check_tokens(&tokens).map_err(text)?;
            let (status, answer) = curl("/v0/quote", Some(&asked.body()))?;
            asked
                .read(status, &answer)
                .map_err(|error| asked.explain(&error))
        }
        _ => Err(USAGE.to_owned()),
    }
}

/// Asks the service and gives the HTTP status and the body.
fn curl(path: &str, post: Option<&str>) -> Result<(u16, String), String> {
    let mut command = Command::new("curl");
    command.args(["--silent", "--show-error", "--max-time", "60"]);
    command.args(["--write-out", "\n%{http_code}"]);
    if post.is_some() {
        command.args(["--header", "content-type: application/json"]);
        command.args(["--data-binary", "@-"]);
    }
    command.arg(format!("{SERVICE}{path}"));
    command.stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = command.spawn().map_err(|error| format!("curl: {error}"))?;
    // Dropping the pipe after writing is what tells curl the body ended.
    if let Some(mut input) = child.stdin.take() {
        input
            .write_all(post.unwrap_or_default().as_bytes())
            .map_err(|error| format!("curl: {error}"))?;
    }
    let done = child
        .wait_with_output()
        .map_err(|error| format!("curl: {error}"))?;
    if !done.status.success() {
        return Err(format!("curl: {}", done.status));
    }
    let out = String::from_utf8(done.stdout).map_err(|_| "curl: not text".to_owned())?;
    let (body, status) = out.rsplit_once('\n').ok_or("curl: no status")?;
    let status = status.parse().map_err(|_| "curl: no status".to_owned())?;
    Ok((status, body.to_owned()))
}
