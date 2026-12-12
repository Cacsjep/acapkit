use super::*;
use acapkit_http::{Answer, Request};
use ed25519_dalek::{Signer, SigningKey};

const SERIAL: &str = "B8A44F000001";

fn encode(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..chunk.len() + 1 {
            out.push(A[(n >> (18 - 6 * i)) as usize & 63] as char);
        }
    }
    out
}

fn signer(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn public(seed: u8) -> String {
    encode(signer(seed).verifying_key().as_bytes())
}

/// A key made the way a vendor makes one.
fn make(seed: u8, payload: &str) -> String {
    let signed = format!("AK1.{}", encode(payload.as_bytes()));
    format!("{signed}.{}", encode(&signer(seed).sign(signed.as_bytes()).to_bytes()))
}

fn license() -> License {
    License::new("metaviz").key("v1", &public(7)).page("https://example.com/get?app={app}&serial={serial}").serial(SERIAL).open()
}

fn day(text: &str) -> Day {
    Day::parse(text).unwrap()
}

#[test]
fn with_licensing_off_the_app_runs_without_a_key() {
    let l = License::new("metaviz").key("v1", &public(7)).serial_from(|| Err("VAPIX is not there on a PC".into())).open();
    if OFF {
        assert_eq!(l.state(), State::Off);
        assert!(l.allowed());
        assert!(l.to_json().contains(r#""state":"off""#) && l.to_json().contains(r#""allowed":true"#));
    } else {
        assert!(!l.allowed(), "without the feature off nothing runs without a key");
    }
}

#[test]
fn days_go_both_ways() {
    for text in ["1970-01-01", "2000-02-29", "2026-12-12", "2027-01-11", "2100-12-31"] {
        assert_eq!(day(text).text(), text);
    }
    assert_eq!(day("2026-12-12").until(day("2027-01-11")), 30);
    assert_eq!(day("1970-01-02").0, 1);
    for bad in ["2026-02-29", "2026-13-01", "2026-1-01", "26-01-01", "2026-01-32", "x"] {
        assert_eq!(Day::parse(bad), None, "{bad}");
    }
}

#[test]
fn the_signature_check_is_ed25519_as_rfc_8032_says() {
    // RFC 8032, 7.1, TEST 2: one byte 0x72.
    let key = public_key("PUAXw-hDiVqStwqnTRt-vJyYLM8uxJaMwM1V8Sr0Zgw").unwrap();
    let signature = Signature::from_bytes(&[
        0x92, 0xa0, 0x09, 0xa9, 0xf0, 0xd4, 0xca, 0xb8, 0x72, 0x0e, 0x82, 0x0b, 0x5f, 0x64, 0x25, 0x40, 0xa2, 0xb2, 0x7b, 0x54, 0x16, 0x50, 0x3f, 0x8f, 0xb3, 0x76, 0x22, 0x23, 0xeb, 0xdb, 0x69, 0xda,
        0x08, 0x5a, 0xc1, 0xe4, 0x3e, 0x15, 0x99, 0x6e, 0x45, 0x8f, 0x36, 0x13, 0xd0, 0xf1, 0x1d, 0x8c, 0x38, 0x7b, 0x2e, 0xae, 0xb4, 0x30, 0x2a, 0xee, 0xb0, 0x0d, 0x29, 0x16, 0x12, 0xbb, 0x0c, 0x00,
    ]);
    assert!(key.verify_strict(&[0x72], &signature).is_ok());
    assert!(key.verify_strict(&[0x73], &signature).is_err());
}

/// Made by `tools/license.mjs` (Node's crypto) with the private key of seed 9: the two sides agree
/// on every byte, and Ed25519 gives the same signature for the same text and key.
const MADE_BY_THE_TOOL: &str = "AK1.eyJhcHAiOiJtZXRhdml6Iiwic2VyaWFsIjoiQjhBNDRGMDAwMDAxIiwia2luZCI6ImRlbW8iLCJ1bnRpbCI6IjIwMjctMDEtMTAiLCJrZXkiOiJ2MSIsImlzc3VlZCI6IjIwMjYtMTItMTIifQ.jXHZqr1FjdyfmC3pDgNJ9_b8DfXXlu4R4nO_dWc8x17tWkLVpkNp2T-SdwZ3zDBLwuHDIPzrqbYX7BoMpnAoCw";

#[test]
fn a_key_made_by_the_kit_tool_is_taken() {
    let payload = r#"{"app":"metaviz","serial":"B8A44F000001","kind":"demo","until":"2027-01-10","key":"v1","issued":"2026-12-12"}"#;
    assert_eq!(make(9, payload), MADE_BY_THE_TOOL);
    let l = License::new("metaviz").key("v1", &public(9)).serial(SERIAL).open();
    assert_eq!(l.check(MADE_BY_THE_TOOL, day("2026-12-12")), State::Demo { until: day("2027-01-10"), days_left: 30, issued: Some(day("2026-12-12")) });
}

#[test]
fn a_paid_key_lets_the_app_run_for_ever() {
    let l = license();
    let key = make(7, r#"{"app":"metaviz","serial":"B8A44F000001","kind":"paid","key":"v1","issued":"2026-12-12"}"#);
    assert_eq!(l.check(&key, day("2099-01-01")), State::Licensed { until: None, issued: Some(day("2026-12-12")) });
    // Spaces and line breaks from copying do not matter, nor small letters in the serial.
    let wrapped = format!("  {}\n{} ", &key[..20], &key[20..]);
    assert!(l.check(&wrapped, day("2027-01-01")).allowed());
    let small = make(7, r#"{"app":"metaviz","serial":"b8a44f000001","kind":"paid","key":"v1"}"#);
    assert!(l.check(&small, day("2027-01-01")).allowed());
}

#[test]
fn a_demo_counts_down_and_ends() {
    let l = license();
    let key = make(7, r#"{"app":"metaviz","serial":"B8A44F000001","kind":"demo","until":"2027-01-10","key":"v1"}"#);
    assert_eq!(l.check(&key, day("2026-12-12")), State::Demo { until: day("2027-01-10"), days_left: 30, issued: None });
    assert_eq!(l.check(&key, day("2027-01-10")).sentence(), "Demo, ends today");
    assert_eq!(l.check(&key, day("2027-01-11")), State::Expired { kind: Kind::Demo, until: day("2027-01-10") });
    assert!(!l.check(&key, day("2027-01-11")).allowed());
    let endless = make(7, r#"{"app":"metaviz","serial":"B8A44F000001","kind":"demo","key":"v1"}"#);
    assert_eq!(l.check(&endless, day("2026-12-12")), State::Invalid { why: "This demo key has no end. Ask the vendor for a new key.".into() });
}

#[test]
fn a_key_for_another_device_app_or_vendor_is_refused() {
    let l = license();
    let other_device = make(7, r#"{"app":"metaviz","serial":"B8A44F000002","kind":"paid","key":"v1"}"#);
    assert_eq!(l.check(&other_device, day("2027-01-01")), State::OtherDevice { serial: "B8A44F000002".into() });
    let other_app = make(7, r#"{"app":"gencam","serial":"B8A44F000001","kind":"paid","key":"v1"}"#);
    assert_eq!(l.check(&other_app, day("2027-01-01")), State::OtherApp { app: "gencam".into() });
    let unknown_key = make(7, r#"{"app":"metaviz","serial":"B8A44F000001","kind":"paid","key":"v2"}"#);
    assert!(matches!(l.check(&unknown_key, day("2027-01-01")), State::Invalid { why } if why.contains("not made for this app")));
    // Signed by someone else under the vendor's key name.
    let forged = make(8, r#"{"app":"metaviz","serial":"B8A44F000001","kind":"paid","key":"v1"}"#);
    assert!(matches!(l.check(&forged, day("2027-01-01")), State::Invalid { why } if why.contains("not valid")));
}

#[test]
fn a_changed_or_broken_key_is_refused() {
    let l = license();
    let key = make(7, r#"{"app":"metaviz","serial":"B8A44F000001","kind":"demo","until":"2027-01-10","key":"v1"}"#);
    // The payload of another device with the signature of this one.
    let other = make(7, r#"{"app":"metaviz","serial":"B8A44F000001","kind":"paid","key":"v1"}"#);
    let swapped = format!("AK1.{}.{}", other.split('.').nth(1).unwrap(), key.split('.').nth(2).unwrap());
    assert!(!l.check(&swapped, day("2026-12-12")).allowed());
    let mut flipped = key.clone().into_bytes();
    let at = flipped.len() - 5;
    flipped[at] = if flipped[at] == b'A' { b'B' } else { b'A' };
    assert!(!l.check(std::str::from_utf8(&flipped).unwrap(), day("2026-12-12")).allowed());
    for broken in ["", "AK1", "AK1..", "hello", &key[..key.len() - 10], &format!("{key}.x"), &key.replacen("AK1", "XY1", 1)] {
        assert!(matches!(l.check(broken, day("2026-12-12")), State::Invalid { .. }), "{broken}");
    }
    assert!(matches!(l.check(&key.replacen("AK1", "AK2", 1), day("2026-12-12")), State::Invalid { why } if why.contains("newer kind")));
}

#[test]
#[cfg(not(feature = "off"))] // licensing on: what a key changes
fn without_a_serial_number_nothing_runs() {
    let l = License::new("metaviz").key("v1", &public(7)).serial_from(|| Err("VAPIX is not there on a PC".into())).open();
    let key = make(7, r#"{"app":"metaviz","serial":"B8A44F000001","kind":"paid","key":"v1"}"#);
    assert_eq!(l.state(), State::NoSerial { why: "VAPIX is not there on a PC".into() });
    assert!(!l.check(&key, day("2027-01-01")).allowed());
    assert_eq!(l.enter(&key).unwrap_err(), "The license cannot be checked: VAPIX is not there on a PC");
}

#[test]
#[should_panic(expected = "is not a public key")]
fn a_wrong_public_key_stops_the_app_at_start() {
    let _ = License::new("metaviz").key("v1", "not a key");
}

#[test]
#[cfg(not(feature = "off"))] // licensing on: what a key changes
fn the_entered_key_is_kept_in_the_data_folder() {
    let path = std::env::temp_dir().join(format!("acapkit-license-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    let open = || License::new("metaviz").key("v1", &public(7)).serial(SERIAL).keep_in(Folder::open(&path).unwrap()).open();
    let l = open();
    assert_eq!(l.state(), State::Missing);
    let wrong = make(7, r#"{"app":"metaviz","serial":"B8A44F000002","kind":"paid","key":"v1"}"#);
    assert!(l.enter(&wrong).unwrap_err().contains("another device"));
    assert_eq!(l.state(), State::Missing, "a refused key is not kept");
    let key = make(7, r#"{"app":"metaviz","serial":"B8A44F000001","kind":"paid","key":"v1"}"#);
    assert!(l.enter(&key).unwrap().allowed());
    assert!(open().allowed(), "the key is there after a restart");
    l.remove().unwrap();
    assert_eq!(open().state(), State::Missing);
    let _ = std::fs::remove_dir_all(&path);
}

fn body(answer: Answer) -> (u16, String) {
    match answer {
        Answer::Full(r) => (r.status, String::from_utf8_lossy(&r.body).into_owned()),
        _ => panic!("a full answer was expected"),
    }
}

#[test]
#[cfg(not(feature = "off"))] // licensing on: what a key changes
fn the_routes_answer_the_page() {
    let l = Arc::new(license());
    let app = routes(App::new("metaviz", "1.0.0", 2799), Level::Viewer, Level::Admin, l.clone());
    let ask = |method: &str, path: &str, data: &str| body(app.handle(Request::new(method, &format!("/local/metaviz/api/{path}"), &[], data.as_bytes())));

    let (status, doc) = ask("GET", "view/license", "");
    assert_eq!(status, 200);
    assert!(doc.contains(r#""state":"missing""#) && doc.contains(r#""allowed":false"#) && doc.contains(r#""serial":"B8A44F000001""#), "{doc}");
    assert!(doc.contains(r#""page":"https://example.com/get?app=metaviz&serial=B8A44F000001""#), "{doc}");

    let (status, doc) = ask("PUT", "admin/license", r#"{"key":"nonsense"}"#);
    assert_eq!(status, 422);
    assert!(doc.contains("This is not a license key"), "{doc}");
    assert_eq!(ask("PUT", "admin/license", "{}").0, 400);

    let until = Day(Day::today().0 + 9).text();
    let demo = make(7, &format!(r#"{{"app":"metaviz","serial":"B8A44F000001","kind":"demo","until":"{until}","key":"v1"}}"#));
    let (status, doc) = ask("PUT", "admin/license", &format!(r#"{{"key":{}}}"#, json::string(&demo)));
    assert_eq!(status, 200, "{doc}");
    assert!(doc.contains(r#""state":"demo""#) && doc.contains(r#""daysLeft":10"#) && doc.contains(r#""entered":true"#), "{doc}");
    assert!(l.allowed());

    let (status, doc) = ask("DELETE", "admin/license", "");
    assert_eq!(status, 200);
    assert!(doc.contains(r#""state":"missing""#), "{doc}");
    assert!(!l.allowed());
}
