// @ts-check
// The demo page. Every rule is in the crate (web/pkg); this file moves text
// between the form, the crate and the service. It asks for prices only.
import init, { check_address, Price } from './pkg/zec_swap_web.js';

const SERVICE = 'https://1click.chaindefuser.com';
const TIMEOUT_MS = 60_000;

// Published test data: the unified address holds a public and an Orchard
// receiver (zcash-test-vectors), the BNB Chain address is from EIP-55.
const SAMPLES = {
  to_zec: {
    amount: '50',
    zec: 'u1snf9yr883aj2hm8pksp9aymnqdwzy42rpzuffevj35hhxeckays5pcpeq7vy2mtgzlcuc4mnh9443qnuyje0yx6h59angywka4v2ap6kchh2j96ezf9w0c0auyz3wwts2lx5gmk2sk9',
  },
  from_zec: { amount: '0.2', zec: 't1V9mnyk5Z5cTNMCkLbaDwSskgJZucTLdgW' },
};
const SAMPLE_OWN = '0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed';

/** @type {Record<string, string>} */
const MESSAGES = {
  zec_address: 'This is not a Zcash mainnet address that can be used.',
  zec_address_empty: 'Enter a Zcash address.',
  zec_address_characters: 'The address has spaces or invisible characters inside.',
  zec_address_link: 'This payment link cannot be used.',
  zec_address_mixed_case: 'The address mixes capital and small letters.',
  zec_address_testnet: 'This is a test network address.',
  zec_address_sapling: 'Sapling addresses are not supported. Use a unified or t address.',
  zec_address_revision: 'This unified address revision is not supported.',
  zec_address_no_orchard: 'This unified address has no Orchard receiver.',
  zec_address_tex_refund: 'A tex address cannot take a refund. Use another address.',
  zec_amount: 'Enter the amount with digits and at most one dot, no commas, for example 1000 or 0.5.',
  zec_amount_places: 'The amount has too many decimal places.',
  zec_amount_large: 'This amount is too large.',
  zec_input: 'Check the BNB Chain address and the other fields.',
  zec_rejected: 'The answer of the service did not pass the checks and was not used.',
  zec_below_min: 'This amount is below the least the service takes.',
  zec_refused: 'The service refused the request.',
  zec_unavailable: 'The service cannot be reached now.',
};
const KINDS = {
  transparent: 'Transparent address: what it receives is public.',
  exchange: 'Exchange (tex) address: what it receives is public.',
  shielded: 'Unified address: the Orchard receiver is paid.',
};

/** @param {string} id */
function element(id) {
  const found = document.getElementById(id);
  if (!found) throw new Error(`no element ${id}`);
  return found;
}
const form = /** @type {HTMLFormElement} */ (element('form'));
const coin = /** @type {HTMLSelectElement} */ (element('coin'));
const amount = /** @type {HTMLInputElement} */ (element('amount'));
const zec = /** @type {HTMLInputElement} */ (element('zec'));
const own = /** @type {HTMLInputElement} */ (element('own'));
const ask = /** @type {HTMLButtonElement} */ (element('ask'));

/** Raised by every change of the form, so a late answer is dropped. */
let generation = 0;

/** @returns {'from_zec' | 'to_zec'} */
function way() {
  const chosen = form.querySelector('input[name="way"]:checked');
  return chosen instanceof HTMLInputElement && chosen.value === 'to_zec' ? 'to_zec' : 'from_zec';
}

/** @param {unknown} thrown The crate throws `code` or `code: detail`. */
function explain(thrown) {
  const text = thrown instanceof Error ? `zec_unavailable: ${thrown.message}` : String(thrown);
  const code = text.split(':')[0] ?? '';
  const message = MESSAGES[code];
  if (!message) return `Something went wrong. (${text})`;
  const detail = text.slice(code.length + 2);
  // The least amount and the service's own words help; the rest is the code's.
  if (detail && code === 'zec_below_min') return `${message} The least is ${detail}. (${code})`;
  if (detail && code === 'zec_refused') return `${message} It says: ${detail} (${code})`;
  return `${message} (${code})`;
}

/** @param {string} id @param {string} text */
function show(id, text) {
  const box = element(id);
  box.textContent = text;
  box.hidden = text === '';
}

function checkAddress() {
  const box = element('address');
  box.replaceChildren();
  box.classList.remove('error');
  box.hidden = zec.value.trim() === '';
  if (box.hidden) return;
  try {
    /** @type {{kind: keyof typeof KINDS, sent: string, narrowed: boolean}} */
    const found = JSON.parse(check_address(zec.value, way()));
    box.append(KINDS[found.kind]);
    if (found.narrowed) {
      const sent = document.createElement('code');
      sent.textContent = found.sent;
      box.append(' Other receivers were left out. Only this is sent:', sent);
    }
  } catch (thrown) {
    box.classList.add('error');
    box.textContent = explain(thrown);
  }
}

function changed() {
  generation += 1;
  const to = way() === 'to_zec';
  element('coin-label').textContent = to ? 'Coin you pay' : 'Coin you get';
  element('amount-label').textContent = to ? `Amount, ${coin.value}` : 'Amount, ZEC';
  element('zec-label').textContent = to ? 'Zcash address to be paid' : 'Zcash address for a refund';
  element('result').hidden = true;
  show('error', '');
  checkAddress();
}

/** Cuts, never rounds up, what is shown to eight places.
 * @param {string} amount */
function short(amount) {
  return amount.replace(/(\.\d{8})\d+$/, '$1');
}

/** @param {string} label @param {string} value */
function figure(label, value) {
  const row = document.createElement('div');
  const name = document.createElement('dt');
  const data = document.createElement('dd');
  name.textContent = label;
  data.textContent = value;
  row.append(name, data);
  return row;
}

/** @param {string} text */
function showFigures(text) {
  /** @type {{pay: string, leastPay: string, expected: string, least: string, seconds: number}} */
  const price = JSON.parse(text);
  const to = way() === 'to_zec';
  const paid = to ? coin.value : 'ZEC';
  const got = to ? 'ZEC' : coin.value;
  const rows = [
    figure('You pay', `${price.pay} ${paid}`),
    figure('Expected', `${short(price.expected)} ${got}`),
    figure('Least you get', `${short(price.least)} ${got}`),
  ];
  // Zero means that the service did not say.
  if (price.seconds > 0) rows.push(figure('Usual time', `about ${Math.max(1, Math.round(price.seconds / 60))} min`));
  if (!to) rows.splice(1, 0, figure('Least payment accepted', `${price.leastPay} ${paid}`));
  element('figures').replaceChildren(...rows);
  element('result').hidden = false;
}

/** @param {string} path @param {RequestInit} [options] */
async function call(path, options = {}) {
  const answer = await fetch(SERVICE + path, {
    ...options,
    credentials: 'omit',
    signal: AbortSignal.timeout(TIMEOUT_MS),
  });
  return { status: answer.status, body: await answer.text() };
}

async function getPrice() {
  generation += 1;
  const mine = generation;
  ask.disabled = true;
  element('result').hidden = true;
  show('error', '');
  /** @type {Price | undefined} */
  let price;
  try {
    price = new Price(way(), coin.value, amount.value, zec.value, own.value, Date.now() / 1000);
    const tokens = await call('/v0/tokens');
    if (tokens.status !== 200) throw `zec_unavailable: tokens: ${tokens.status}`;
    price.check_tokens(tokens.body);
    const answer = await call('/v0/quote', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: price.body(),
    });
    const figures = price.read(answer.status, answer.body);
    if (mine === generation) showFigures(figures);
  } catch (thrown) {
    if (mine === generation) show('error', explain(thrown));
  } finally {
    price?.free();
    ask.disabled = false;
  }
}

try {
  await init();
  form.addEventListener('input', changed);
  form.addEventListener('submit', (event) => {
    event.preventDefault();
    void getPrice();
  });
  element('sample').addEventListener('click', () => {
    const sample = SAMPLES[way()];
    coin.value = 'USDT';
    amount.value = sample.amount;
    zec.value = sample.zec;
    own.value = SAMPLE_OWN;
    changed();
  });
  ask.disabled = false;
  changed();
} catch {
  show('error', 'The WebAssembly part did not load. Run web/build.sh and open the page through a web server.');
}
