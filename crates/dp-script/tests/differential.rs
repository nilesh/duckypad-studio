//! Differential tests against the DuckStack reference compiler (DPS-049).
//! Expected output comes from `planning/tools/gen_compiler_fixtures.py`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use dp_script::{ImportSources, KeyFlags, compile, compile_key};

fn run(path: &str) -> (usize, Vec<String>) {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let cases: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap();
    let mut failures = Vec::new();
    for c in &cases {
        let name = c["name"].as_str().unwrap();
        let src = c["source"].as_str().unwrap();
        let imports = c["imports"]
            .as_bool()
            .unwrap_or(false)
            .then(|| ImportSources::configurator(c["user_header"].as_str()));
        let got = if c["mode"] == "key" {
            compile_key(
                src,
                KeyFlags {
                    allow_abort: c["allow_abort"].as_bool().unwrap_or(false),
                    dont_repeat: c["dont_repeat"].as_bool().unwrap_or(false),
                },
                imports.as_ref(),
            )
        } else {
            compile(src)
        };
        match (c.get("ok").and_then(|v| v.as_str()), got) {
            (Some(hex), Ok(bytes)) => {
                let want = hex::decode(hex).unwrap();
                if want != bytes {
                    let at = want
                        .iter()
                        .zip(&bytes)
                        .position(|(a, b)| a != b)
                        .unwrap_or(want.len().min(bytes.len()));
                    failures.push(format!(
                        "{name}: bytes differ at {at} (want {} bytes, got {})",
                        want.len(),
                        bytes.len()
                    ));
                }
            }
            (Some(_), Err(e)) => failures.push(format!("{name}: reference compiles, we fail: {e}")),
            (None, Ok(_)) => failures.push(format!(
                "{name}: reference fails ({}), we compile",
                c["error"]
            )),
            (None, Err(e)) => {
                let want_line = c["error_line"].as_i64().unwrap_or(0);
                if want_line != 0 && e.line != want_line {
                    failures.push(format!(
                        "{name}: error line {} want {want_line} ({e})",
                        e.line
                    ));
                }
            }
        }
    }
    (cases.len(), failures)
}

#[test]
fn vendored_corpus_is_byte_identical() {
    let (n, failures) = run(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/reference.json"
    ));
    assert!(n > 100);
    assert!(
        failures.is_empty(),
        "{} of {n} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn stress_corpus_is_byte_identical() {
    let (n, failures) = run(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/stress.json"
    ));
    assert!(n > 1000);
    assert!(
        failures.is_empty(),
        "{} of {n} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Extra corpora kept out of git (a real card dump, generated cases).
/// Run: `DP_COMPILER_FIXTURES=/path/a.json cargo test -p dp-script -- --ignored`
#[test]
#[ignore = "needs DP_COMPILER_FIXTURES"]
fn extra_corpus_is_byte_identical() {
    let paths = std::env::var("DP_COMPILER_FIXTURES").expect("set DP_COMPILER_FIXTURES");
    for path in paths.split(':') {
        let (n, failures) = run(path);
        println!("{path}: {n} cases, {} differ", failures.len());
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
