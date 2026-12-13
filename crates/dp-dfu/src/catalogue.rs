//! The firmware folder on GitHub (DPS-130).
//!
//! As the official configurator does (`src/check_update.py`,
//! `get_firmware_update_status_dp20`): list
//! `repos/dekuNukem/duckyPad/contents/firmware?ref=master`, keep files named
//! `duckypad_v<version>.dfu` and sort the versions as numbers.

use serde::Deserialize;
use sha1::{Digest, Sha1};
use thiserror::Error;

use crate::fetch::{Fetch, FetchError};
use crate::version::{self, Version};

pub const LISTING_URL: &str =
    "https://api.github.com/repos/dekuNukem/duckyPad/contents/firmware?ref=master";
/// The folder in the browser, for "Release notes".
pub const FOLDER_URL: &str = "https://github.com/dekuNukem/duckyPad/tree/master/firmware";
const ACCEPT_JSON: &str = "application/vnd.github+json";
const ACCEPT_ANY: &str = "application/octet-stream";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub name: String,
    pub size: u64,
    /// Git blob SHA-1, hex.
    pub sha: String,
    pub download_url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateStatus {
    UpToDate,
    UpdateAvailable(Version),
    /// The duckyPad runs a version newer than any on GitHub.
    NewerThanPublished(Version),
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CatalogueError {
    #[error("GitHub's answer could not be read: {0}")]
    Parse(String),
    #[error("The download is {got} bytes; GitHub lists {expected}.")]
    SizeMismatch { expected: u64, got: u64 },
    #[error("The download does not match GitHub's checksum for {0}.")]
    ShaMismatch(String),
    #[error("The download address {0:?} is not on GitHub.")]
    BadUrl(String),
    #[error("{0}")]
    Fetch(#[from] FetchError),
}

#[derive(Deserialize)]
struct Entry {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    sha: String,
    #[serde(default)]
    download_url: Option<String>,
}

/// Releases from a GitHub contents listing, oldest first.
pub fn parse_listing(json: &str) -> Result<Vec<Release>, CatalogueError> {
    let entries: Vec<Entry> =
        serde_json::from_str(json).map_err(|e| CatalogueError::Parse(e.to_string()))?;
    let mut out: Vec<Release> = entries
        .into_iter()
        .filter(|e| e.kind == "file")
        .filter_map(|e| {
            let version = version::from_file_name(&e.name)?;
            Some(Release {
                version,
                name: e.name,
                size: e.size,
                sha: e.sha,
                download_url: e.download_url?,
            })
        })
        .collect();
    out.sort_by_key(|r| r.version);
    Ok(out)
}

pub fn latest(releases: &[Release]) -> Option<&Release> {
    releases.iter().max_by_key(|r| r.version)
}

pub fn status(releases: &[Release], running: Version) -> UpdateStatus {
    match latest(releases) {
        None => UpdateStatus::Unknown,
        Some(r) if r.version == running => UpdateStatus::UpToDate,
        Some(r) if r.version > running => UpdateStatus::UpdateAvailable(r.version),
        Some(r) => UpdateStatus::NewerThanPublished(r.version),
    }
}

/// Git's blob hash: SHA-1 of `blob <len>\0` followed by the bytes.
pub fn git_blob_sha(bytes: &[u8]) -> String {
    let mut h = Sha1::new();
    h.update(format!("blob {}\0", bytes.len()).as_bytes());
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Checks a download against the listing.
pub fn verify_download(release: &Release, bytes: &[u8]) -> Result<(), CatalogueError> {
    let got = bytes.len() as u64;
    if got != release.size {
        return Err(CatalogueError::SizeMismatch {
            expected: release.size,
            got,
        });
    }
    if !git_blob_sha(bytes).eq_ignore_ascii_case(&release.sha) {
        return Err(CatalogueError::ShaMismatch(release.name.clone()));
    }
    tracing::info!(target: "dfu.download.verified", name = %release.name, bytes = got);
    Ok(())
}

/// Fetches the listing.
pub fn fetch_releases(f: &dyn Fetch) -> Result<Vec<Release>, CatalogueError> {
    let body = f.get(LISTING_URL, ACCEPT_JSON)?;
    let releases = parse_listing(&String::from_utf8_lossy(&body))?;
    tracing::info!(target: "dfu.catalogue.fetched", count = releases.len(),
        latest = ?latest(&releases).map(|r| r.version.to_string()));
    Ok(releases)
}

/// Downloads a release and checks it against the listing. Only GitHub
/// addresses are fetched.
pub fn download(f: &dyn Fetch, release: &Release) -> Result<Vec<u8>, CatalogueError> {
    let url = &release.download_url;
    let allowed = ["https://raw.githubusercontent.com/", "https://github.com/"];
    if !allowed.iter().any(|p| url.starts_with(p)) {
        return Err(CatalogueError::BadUrl(url.clone()));
    }
    let bytes = f.get(url, ACCEPT_ANY)?;
    verify_download(release, &bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;
    use crate::dfuse::tests::REAL;
    use std::cell::RefCell;

    fn v(major: u8, minor: u8, patch: u8) -> Version {
        Version {
            major,
            minor,
            patch,
        }
    }

    fn entry(name: &str, kind: &str, size: u64, sha: &str) -> String {
        format!(
            r#"{{"name":"{name}","path":"firmware/{name}","type":"{kind}","size":{size},"sha":"{sha}","download_url":{}}}"#,
            if kind == "file" {
                format!(
                    "\"https://raw.githubusercontent.com/dekuNukem/duckyPad/master/firmware/{name}\""
                )
            } else {
                "null".into()
            }
        )
    }

    fn listing(entries: &[String]) -> String {
        format!("[{}]", entries.join(","))
    }

    #[test]
    fn keeps_only_dfu_files_sorted() {
        let json = listing(&[
            entry("duckypad_v3.0.4.dfu", "file", 62_797, &git_blob_sha(REAL)),
            entry("README.md", "file", 10, "x"),
            entry("old", "dir", 0, "y"),
            entry("duckypad_v2.4.0.dfu", "file", 50_000, "z"),
            entry("duckypad_vX.dfu", "file", 1, "q"),
            entry("DPP_FW_3.0.4.bin", "file", 1, "q"),
        ]);
        let r = parse_listing(&json).unwrap();
        let names: Vec<&str> = r.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["duckypad_v2.4.0.dfu", "duckypad_v3.0.4.dfu"]);
        assert_eq!(r[1].size, 62_797);
        assert!(r[1].download_url.ends_with("/firmware/duckypad_v3.0.4.dfu"));
    }

    #[test]
    fn numeric_sort() {
        let json = listing(&[
            entry("duckypad_v3.10.0.dfu", "file", 1, "a"),
            entry("duckypad_v3.9.0.dfu", "file", 1, "b"),
            entry("duckypad_v3.0.10.dfu", "file", 1, "c"),
        ]);
        let r = parse_listing(&json).unwrap();
        assert_eq!(latest(&r).unwrap().version, v(3, 10, 0));
        assert_eq!(r[0].version, v(3, 0, 10));
    }

    #[test]
    fn status_against_running() {
        let r = parse_listing(&listing(&[entry("duckypad_v3.0.4.dfu", "file", 1, "a")])).unwrap();
        assert_eq!(status(&r, v(3, 0, 4)), UpdateStatus::UpToDate);
        assert_eq!(
            status(&r, v(3, 0, 3)),
            UpdateStatus::UpdateAvailable(v(3, 0, 4))
        );
        assert_eq!(
            status(&r, v(3, 1, 0)),
            UpdateStatus::NewerThanPublished(v(3, 0, 4))
        );
        assert_eq!(status(&[], v(3, 0, 4)), UpdateStatus::Unknown);
    }

    #[test]
    fn verifies_blob_sha_and_size() {
        let good = Release {
            version: v(3, 0, 4),
            name: "duckypad_v3.0.4.dfu".into(),
            size: REAL.len() as u64,
            sha: git_blob_sha(REAL),
            download_url: String::new(),
        };
        assert!(verify_download(&good, REAL).is_ok());
        let mut bad = REAL.to_vec();
        bad[100] ^= 1;
        assert_eq!(
            verify_download(&good, &bad),
            Err(CatalogueError::ShaMismatch("duckypad_v3.0.4.dfu".into()))
        );
        assert_eq!(
            verify_download(&good, &REAL[..100]),
            Err(CatalogueError::SizeMismatch {
                expected: 62_797,
                got: 100
            })
        );
        // Git's well-known hash of the empty blob.
        assert_eq!(
            git_blob_sha(b""),
            "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"
        );
    }

    #[test]
    fn bad_input() {
        assert!(matches!(
            parse_listing("not json"),
            Err(CatalogueError::Parse(_))
        ));
        assert!(matches!(
            parse_listing(r#"{"message":"API rate limit exceeded"}"#),
            Err(CatalogueError::Parse(_))
        ));
        assert_eq!(parse_listing("[]").unwrap(), vec![]);
    }

    /// Serves canned answers and records the URLs asked for.
    struct Canned {
        answers: Vec<(String, Result<Vec<u8>, FetchError>)>,
        asked: RefCell<Vec<String>>,
    }

    impl Fetch for Canned {
        fn get(&self, url: &str, _accept: &str) -> Result<Vec<u8>, FetchError> {
            self.asked.borrow_mut().push(url.to_string());
            self.answers
                .iter()
                .find(|(u, _)| u == url)
                .map(|(_, r)| r.clone())
                .unwrap_or(Err(FetchError::Http(404)))
        }
    }

    #[test]
    fn fetches_listing_and_download() {
        let json = listing(&[entry(
            "duckypad_v3.0.4.dfu",
            "file",
            62_797,
            &git_blob_sha(REAL),
        )]);
        let url = "https://raw.githubusercontent.com/dekuNukem/duckyPad/master/firmware/duckypad_v3.0.4.dfu";
        let f = Canned {
            answers: vec![
                (LISTING_URL.into(), Ok(json.into_bytes())),
                (url.into(), Ok(REAL.to_vec())),
            ],
            asked: RefCell::new(vec![]),
        };
        let r = fetch_releases(&f).unwrap();
        let bytes = download(&f, latest(&r).unwrap()).unwrap();
        assert_eq!(bytes, REAL);
        assert_eq!(f.asked.borrow().len(), 2);
    }

    #[test]
    fn network_errors_and_foreign_urls() {
        let f = Canned {
            answers: vec![(
                LISTING_URL.into(),
                Err(FetchError::Network("offline".into())),
            )],
            asked: RefCell::new(vec![]),
        };
        assert!(matches!(
            fetch_releases(&f),
            Err(CatalogueError::Fetch(FetchError::Network(_)))
        ));
        let evil = Release {
            version: v(3, 0, 4),
            name: "duckypad_v3.0.4.dfu".into(),
            size: 1,
            sha: String::new(),
            download_url: "https://example.com/duckypad_v3.0.4.dfu".into(),
        };
        assert!(matches!(
            download(&f, &evil),
            Err(CatalogueError::BadUrl(_))
        ));
        assert!(f.asked.borrow().iter().all(|u| !u.contains("example.com")));
    }
}
