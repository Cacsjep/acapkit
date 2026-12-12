# License keys: `acapkit-license` and `<ak-license>`

An app that is sold checks a license key of its vendor on the device. The kit knows no vendor and
sells nothing: the app names its vendor's public keys and the page where a key is got, and the
vendor makes keys with a private key that only the vendor has. Axis's own licensing
(`copyProtection` in the manifest, `liblicensekey`) is not used: it ties an app to the vendor's
account at Axis, and the kit cannot write those manifest fields (versions.md).

## 1. The key

One line of text:

```
AK1.<payload>.<signature>
```

- `payload`: a JSON object, UTF-8, in base64url without padding.
- `signature`: Ed25519 (RFC 8032), 64 bytes in base64url without padding, over the ASCII bytes of
  `AK1.<payload>` exactly as they stand in the key.
- `AK1` is the version of the format. A key of a later version is refused with "a newer kind".

The payload:

| Key | Value | Required |
| --- | --- | --- |
| `app` | the app's `name` from `acap.json` | yes |
| `serial` | the device's serial number, twelve hexadecimal digits in capitals, no separators | yes |
| `kind` | `"paid"` or `"demo"` | yes |
| `until` | the last day the key is good for, `YYYY-MM-DD`, compared with the device's clock in UTC | for a demo; left out for a key without an end |
| `key` | the name of the signing key; the app holds a public key per name | yes |
| `issued` | the day it was made, `YYYY-MM-DD`; shown only | no |

Other keys are allowed and ignored, so a vendor may add its own (an order number). A demo of 30
days made today has `until` = today + 29: the app counts today as a day left.

## 2. What the device checks

In this order; the first that fails is the state:

1. A serial number could be read (`basicdeviceinfo.cgi` through `acapkit-vapix`): else `no-serial`.
2. A key was entered: else `missing`.
3. The format, the name of the signing key and the signature: else `invalid`.
4. `app` is this app: else `other-app`.
5. `serial` is this device: else `other-device`.
6. `until`, if there is one, is today or later: else `expired`.
7. `licensed` for `paid`, `demo` with its days left for `demo`.

`License::allowed()` is true for `licensed`, `demo` and `off`. A key that would not let the app run
on this device today is refused when it is entered, and the kept key stays. The entered key lives
in `localdata/license.key` and stays through updates of the app.

Nothing goes over the network. What this cannot do: stop a device whose clock is set back from
running a demo longer, and take a key back once given out. The code is open; the protection is
the vendor's private key and nothing else.

## 3. In the app

```rust
use acapkit_license::{License, serial_from_vapix};

let license = License::new("<appName>")
    .key("v1", "<public key, 32 bytes in base64url>")
    .page("https://<vendor>/license?app={app}&serial={serial}");
let license = match vapix.clone() {
    Some(v) => license.serial_from(serial_from_vapix(v)),
    None => license.serial("B8A44F000000"), // on a PC
};
let license = Arc::new(license.keep_in(Folder::app()?).open());
let app = acapkit_license::routes(app, Level::Viewer, Level::Admin, license.clone());
// before the part that is sold:
if !license.allowed() { /* off, and the page says why */ }
```

- `.dbus(acapkit_vapix::DBUS_METHOD)` on the `App`, for the serial number.
- On the page: `<ak-license src="../api/admin/license">`. An operator or viewer sees the state
  from `api/view/license` and no field.
- What the app does without a license is the app's choice. The kit's advice: the page opens and
  says what is missing, the part that is sold is off, data already kept stays readable.
- `License::key` panics on a text that is not a public key: the author's mistake, found at the
  first start and by `cargo test`.

## 4. Licensing off, for development

`"license": "off"` in `acap.json` builds the app with the crate's feature `off`: every state is
`off`, `allowed()` is true, `<ak-license>` shows "Licensing off". On a PC:
`cargo run --features acapkit-license/off`.

- Nothing on the device switches it. A package is built with licensing or without.
- The build warns, names the package `<name>_<version>_license_off_<arch>.eap`, and refuses to build
  at all on a GitHub tag (a release) while the key says `off`.
- Remove the key, or set `"license": "on"`, to build with licensing.

## 5. Making keys

Any Ed25519 implementation makes valid keys. The kit has one in Node, without packages:

```
node acapkit/tools/acap.mjs license keygen vendor.pem        # once: the private key into vendor.pem, the public key printed
node acapkit/tools/acap.mjs license sign --private vendor.pem --name v1 --app <appName> --serial B8A44F000000            # paid, no end
node acapkit/tools/acap.mjs license sign --private vendor.pem --name v1 --app <appName> --serial B8A44F000000 --demo 30  # a demo of 30 days
node acapkit/tools/acap.mjs license read <key> --public <public key>                                                  # what a key says, and whether it is signed
```

`tools/license.mjs` exports `makeKey` and `readKey` for a vendor's own server in Node. In Go,
`crypto/ed25519` with `base64.RawURLEncoding` gives the same bytes: Ed25519 signs the same text
with the same key to the same signature, so the kit's tests hold a key made by the Node tool and
check that Rust makes it byte for byte.

- The private key is never committed and never put into an app. Whoever has it makes keys for
  every app that names its public key.
- To change keys: add the new public key under a new name to the app (`.key("v2", ..)`), release,
  sign new keys with `v2`. Keys signed with `v1` keep working as long as the app names `v1`.

## 6. Tried

- `cargo test -p acapkit-license`, with and without the feature `off`: the RFC 8032 test vector, a
  key made by the Node tool, every state, the kept file, the routes.
- `<ak-license>` in the gallery, every state, with real mouse and key events (`uicheck`).
- **Not tried on a device**: reading the serial number through VAPIX, and a whole app with a key.
  The crate is used by no example yet.
