// License keys for apps that use acapkit-license: a vendor's key pair, and keys signed with it.
// Only Node's own crypto is used. The private key never leaves the file it was written to.
//
//   node tools/acap.mjs license keygen <file>      a new key pair: the private key into <file>, the public key printed
//   node tools/acap.mjs license sign --private <file> --name <key name> --app <app> --serial <serial> [--demo <days> | --until YYYY-MM-DD]
//   node tools/acap.mjs license read <key> [--public <public key>]
//
// The format is in crates/acapkit-license/src/lib.rs and reference/license.md.
import { createPrivateKey, createPublicKey, generateKeyPairSync, sign, verify } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';

export const FORMAT = 'AK1';
const b64 = (bytes) => Buffer.from(bytes).toString('base64url');
const day = (date) => date.toISOString().slice(0, 10);

/** The serial number as the kit compares it: twelve hexadecimal digits in capitals. */
export function serialNumber(text) {
  const s = String(text || '').replace(/[:\- ]/g, '').toUpperCase();
  if (!/^[0-9A-F]{12}$/.test(s)) throw new Error(`"${text}" is not a serial number of a device: twelve hexadecimal digits are needed`);
  return s;
}

/** The public key as the app names it: 32 bytes in base64url. */
export function publicText(key) {
  return (key.type === 'public' ? key : createPublicKey(key)).export({ format: 'jwk' }).x;
}

/** A public key object from its base64 or base64url text. */
export function publicKey(text) {
  return createPublicKey({ key: { kty: 'OKP', crv: 'Ed25519', x: Buffer.from(text, 'base64').toString('base64url') }, format: 'jwk' });
}

/**
 * Makes a key. `privateKey` is a KeyObject or PEM text. `until` is the last day (YYYY-MM-DD) and
 * required for a demo; `days` instead gives a demo of that many days, today counted.
 */
export function makeKey({ privateKey, name, app, serial, kind = 'paid', until, days, issued = day(new Date()) }) {
  if (!name || !app) throw new Error('A key needs the name of the signing key and the app');
  if (kind !== 'paid' && kind !== 'demo') throw new Error('kind is "paid" or "demo"');
  if (days !== undefined) until = day(new Date(Date.parse(issued) + (Number(days) - 1) * 86400000));
  if (kind === 'demo' && !until) throw new Error('A demo needs an end: --demo <days> or --until YYYY-MM-DD');
  if (until && !/^\d{4}-\d{2}-\d{2}$/.test(until)) throw new Error(`"${until}" is not a day as YYYY-MM-DD`);
  const payload = { app, serial: serialNumber(serial), kind, ...(until ? { until } : {}), key: name, issued };
  const signed = `${FORMAT}.${b64(JSON.stringify(payload))}`;
  return `${signed}.${b64(sign(null, Buffer.from(signed), typeof privateKey === 'string' ? createPrivateKey(privateKey) : privateKey))}`;
}

/** What a key says, and with a public key whether its signature holds. Checks nothing else. */
export function readKey(text, publicKeyText) {
  const [format, payload, signature, more] = String(text).replace(/\s/g, '').split('.');
  if (format !== FORMAT || !payload || !signature || more !== undefined) throw new Error('This is not a license key: it starts with AK1. and has three parts');
  const fields = JSON.parse(Buffer.from(payload, 'base64url').toString('utf8'));
  const valid = publicKeyText ? verify(null, Buffer.from(`${format}.${payload}`), publicKey(publicKeyText), Buffer.from(signature, 'base64url')) : undefined;
  return { ...fields, ...(valid === undefined ? {} : { valid }) };
}

function option(args, name) {
  const at = args.indexOf(`--${name}`);
  return at < 0 ? undefined : args[at + 1];
}

export async function license(args) {
  const [what, first] = args;
  if (what === 'keygen') {
    if (!first) throw new Error('Use: license keygen <file for the private key>');
    if (existsSync(first)) throw new Error(`${first} is there already. A key pair is made once; a second one would make the first keys useless.`);
    const { privateKey, publicKey: pub } = generateKeyPairSync('ed25519');
    writeFileSync(first, privateKey.export({ format: 'pem', type: 'pkcs8' }), { mode: 0o600 });
    console.log(`The private key is in ${first}. Keep it safe and never commit it: whoever has it can make keys for your apps.`);
    console.log(`The public key, for License::key("<name>", ".."):\n${publicText(pub)}`);
  } else if (what === 'sign') {
    const file = option(args, 'private');
    if (!file) throw new Error('Use: license sign --private <file> --name <key name> --app <app> --serial <serial> [--demo <days> | --until YYYY-MM-DD]');
    const demo = option(args, 'demo');
    const until = option(args, 'until');
    console.log(makeKey({ privateKey: readFileSync(file, 'utf8'), name: option(args, 'name'), app: option(args, 'app'), serial: option(args, 'serial'), kind: demo || args.includes('--demo') ? 'demo' : 'paid', days: demo, until }));
  } else if (what === 'read') {
    if (!first) throw new Error('Use: license read <key> [--public <public key>]');
    console.log(JSON.stringify(readKey(first, option(args, 'public')), null, 2));
  } else {
    throw new Error('Use: license keygen <file> | license sign --private <file> --name <key name> --app <app> --serial <serial> [--demo <days> | --until YYYY-MM-DD] | license read <key> [--public <key>]');
  }
}
