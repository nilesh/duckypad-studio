//! HTTPS downloads through the system `curl` (DEC-018), behind a trait so
//! tests need no network.

use std::process::Command;

use thiserror::Error;

pub const TIMEOUT_SECS: u32 = 20;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FetchError {
    #[error("Couldn't reach GitHub ({0}).")]
    Network(String),
    #[error("GitHub answered with HTTP {0}.")]
    Http(u16),
    #[error("GitHub did not answer within {TIMEOUT_SECS} seconds.")]
    Timeout,
    #[error("Couldn't run curl: {0}")]
    Spawn(String),
}

pub trait Fetch {
    /// GET `url` with an `Accept` header; the body on HTTP 2xx.
    fn get(&self, url: &str, accept: &str) -> Result<Vec<u8>, FetchError>;
}

/// `/usr/bin/curl` (macOS ships it), or `curl` on the path elsewhere.
#[derive(Debug, Default, Clone, Copy)]
pub struct Curl;

impl Curl {
    fn program() -> &'static str {
        if std::path::Path::new("/usr/bin/curl").exists() {
            "/usr/bin/curl"
        } else {
            "curl"
        }
    }

    /// The arguments for one request. `--fail` turns HTTP errors into exit
    /// code 22; `--write-out` appends the status so it can be reported.
    pub fn args(url: &str, accept: &str) -> Vec<String> {
        vec![
            "--silent".into(),
            "--show-error".into(),
            "--location".into(),
            "--proto".into(),
            "=https".into(),
            "--max-time".into(),
            TIMEOUT_SECS.to_string(),
            "--header".into(),
            format!("Accept: {accept}"),
            "--header".into(),
            "User-Agent: duckyPad-Studio".into(),
            "--write-out".into(),
            "\n%{http_code}".into(),
            "--".into(),
            url.into(),
        ]
    }
}

/// Splits curl's output into body and the status line `--write-out` added, and
/// maps curl's exit code (curl(1), EXIT CODES).
pub fn interpret(code: Option<i32>, stdout: &[u8], stderr: &str) -> Result<Vec<u8>, FetchError> {
    let split = stdout.iter().rposition(|&b| b == b'\n');
    let (body, status) = match split {
        Some(i) => (
            stdout.get(..i).unwrap_or(&[]),
            std::str::from_utf8(stdout.get(i + 1..).unwrap_or(&[])).unwrap_or(""),
        ),
        None => (&[][..], std::str::from_utf8(stdout).unwrap_or("")),
    };
    let http: u16 = status.trim().parse().unwrap_or(0);
    match code {
        Some(0) if (200..300).contains(&http) => Ok(body.to_vec()),
        Some(0) => Err(FetchError::Http(http)),
        Some(28) => Err(FetchError::Timeout),
        // 5: proxy, 6: host, 7: connect, 35/60: TLS, 52/56: no reply / receive.
        Some(5 | 6 | 7 | 35 | 52 | 56 | 60) => Err(FetchError::Network(first_line(stderr))),
        Some(22) => Err(FetchError::Http(http)),
        Some(c) => Err(FetchError::Network(format!(
            "curl exit {c}: {}",
            first_line(stderr)
        ))),
        None => Err(FetchError::Spawn("curl was stopped".into())),
    }
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").trim().to_string()
}

impl Fetch for Curl {
    fn get(&self, url: &str, accept: &str) -> Result<Vec<u8>, FetchError> {
        let out = Command::new(Self::program())
            .args(Self::args(url, accept))
            .output()
            .map_err(|e| FetchError::Spawn(e.to_string()))?;
        let r = interpret(
            out.status.code(),
            &out.stdout,
            &String::from_utf8_lossy(&out.stderr),
        );
        if let Err(e) = &r {
            tracing::warn!(target: "dfu.catalogue.error", %url, error = %e);
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curl_exit_codes() {
        assert_eq!(interpret(Some(0), b"[1]\n200", ""), Ok(b"[1]".to_vec()));
        assert_eq!(
            interpret(Some(0), b"line1\nline2\n200", ""),
            Ok(b"line1\nline2".to_vec())
        );
        assert_eq!(
            interpret(Some(0), b"{}\n403", ""),
            Err(FetchError::Http(403))
        );
        assert_eq!(
            interpret(Some(22), b"\n404", "error"),
            Err(FetchError::Http(404))
        );
        assert_eq!(interpret(Some(28), b"", ""), Err(FetchError::Timeout));
        assert_eq!(
            interpret(
                Some(6),
                b"",
                "curl: (6) Could not resolve host: api.github.com\n"
            ),
            Err(FetchError::Network(
                "curl: (6) Could not resolve host: api.github.com".into()
            ))
        );
        assert!(matches!(
            interpret(Some(99), b"", "x"),
            Err(FetchError::Network(_))
        ));
        assert!(matches!(
            interpret(None, b"", ""),
            Err(FetchError::Spawn(_))
        ));
    }

    #[test]
    fn https_only_with_timeout() {
        let a = Curl::args("https://api.github.com/x", "application/json");
        assert!(a.windows(2).any(|w| w[0] == "--proto" && w[1] == "=https"));
        assert!(a.windows(2).any(|w| w[0] == "--max-time" && w[1] == "20"));
        assert_eq!(
            a.last().map(String::as_str),
            Some("https://api.github.com/x")
        );
        assert!(a.iter().rev().nth(1).is_some_and(|s| s == "--"));
    }
}
