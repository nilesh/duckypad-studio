//! DfuSe firmware files (ST UM0391), read the way dfu-util reads them
//! (`src/dfu_file.c` `dfu_load_file` for the suffix, `src/dfuse.c`
//! `dfuse_do_dfuse_dnload` for the rest, dfu-util f9a537c).
//!
//! Layout, little-endian:
//! - prefix, 11 bytes: `DfuSe`, format version (1), image size u32, target count u8
//! - per target, 274 bytes: `Target`, alternate setting u8, named u32,
//!   name (255 bytes), target size u32, element count u32; then its elements
//! - per element: address u32, size u32, data
//! - suffix, 16 bytes: bcdDevice, idProduct, idVendor, bcdDFU (0x011A for
//!   DfuSe), `UFD` reversed, suffix length (16), CRC u32

use thiserror::Error;

use crate::crc::dfu_crc;

pub const SUFFIX_LEN: usize = 16;
pub const PREFIX_LEN: usize = 11;
pub const TARGET_PREFIX_LEN: usize = 274;
pub const ELEMENT_HEADER_LEN: usize = 8;
/// bcdDFU of a DfuSe file (dfu-util `dfuse_do_dnload`: `file->bcdDFU == 0x11a`).
pub const BCD_DFUSE: u16 = 0x011A;
const NAME_LEN: usize = 255;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suffix {
    pub bcd_device: u16,
    pub product: u16,
    pub vendor: u16,
    pub bcd_dfu: u16,
    pub crc: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    pub address: u32,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub alt: u8,
    /// `None` when the target's "named" field is zero.
    pub name: Option<String>,
    pub elements: Vec<Element>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DfuseFile {
    pub suffix: Suffix,
    pub targets: Vec<Target>,
}

/// Why a file is not a valid DfuSe file. The text is shown on the screen.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DfuseError {
    #[error("The file is too short to be a firmware file ({0} bytes).")]
    TooShort(usize),
    #[error("The file has no DFU suffix (the last 16 bytes do not end in a DFU signature).")]
    NoSuffix,
    #[error("The DFU suffix length is {0}; it must be at least 16.")]
    SuffixLength(u8),
    #[error(
        "The file is damaged: its checksum is {computed:#010X} but the file says {stored:#010X}."
    )]
    CrcMismatch { stored: u32, computed: u32 },
    #[error("The file is a plain DFU file (version {0:#06X}), not a DfuSe file.")]
    NotDfuSe(u16),
    #[error("The file does not start with the DfuSe signature.")]
    NoPrefix,
    #[error("DfuSe format version {0} is not supported (only 1).")]
    PrefixVersion(u8),
    #[error("The DfuSe header says {stated} bytes but the file holds {actual}.")]
    ImageSize { stated: u32, actual: usize },
    #[error("The file holds no firmware image.")]
    NoTargets,
    #[error("Image {0} does not start with the Target signature.")]
    TargetSignature(usize),
    #[error("Image {index} says it is {stated} bytes but its parts add up to {actual}.")]
    TargetSize {
        index: usize,
        stated: u32,
        actual: u64,
    },
    #[error("The file ends in the middle of {0}.")]
    Truncated(&'static str),
    #[error("The file has {0} unexpected bytes after its last image.")]
    Leftover(usize),
}

/// Reads fields front to back; every read is bounds-checked.
struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize, what: &'static str) -> Result<&'a [u8], DfuseError> {
        let end = self.pos.checked_add(n).ok_or(DfuseError::Truncated(what))?;
        let s = self
            .bytes
            .get(self.pos..end)
            .ok_or(DfuseError::Truncated(what))?;
        self.pos = end;
        Ok(s)
    }
    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    match b.get(i..i + 2) {
        Some(&[a, c]) => u16::from_le_bytes([a, c]),
        _ => 0,
    }
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    match b.get(i..i + 4) {
        Some(&[a, c, d, e]) => u32::from_le_bytes([a, c, d, e]),
        _ => 0,
    }
}

/// Reads and checks the 16-byte DFU suffix. Returns it and its length field.
pub fn parse_suffix(bytes: &[u8]) -> Result<(Suffix, usize), DfuseError> {
    if bytes.len() < SUFFIX_LEN {
        return Err(DfuseError::TooShort(bytes.len()));
    }
    let start = bytes.len() - SUFFIX_LEN;
    let s = bytes
        .get(start..)
        .ok_or(DfuseError::TooShort(bytes.len()))?;
    // dfu-util checks the signature bytes in reverse: s[8..11] == "UFD".
    if s.get(8..11) != Some(b"UFD".as_slice()) {
        return Err(DfuseError::NoSuffix);
    }
    let stored = u32_at(s, 12);
    let body = bytes
        .get(..bytes.len() - 4)
        .ok_or(DfuseError::TooShort(bytes.len()))?;
    let computed = dfu_crc(body);
    if stored != computed {
        return Err(DfuseError::CrcMismatch { stored, computed });
    }
    let len = s.get(11).copied().unwrap_or(0);
    if usize::from(len) < SUFFIX_LEN {
        return Err(DfuseError::SuffixLength(len));
    }
    if usize::from(len) > bytes.len() {
        return Err(DfuseError::TooShort(bytes.len()));
    }
    Ok((
        Suffix {
            bcd_device: u16_at(s, 0),
            product: u16_at(s, 2),
            vendor: u16_at(s, 4),
            bcd_dfu: u16_at(s, 6),
            crc: stored,
        },
        usize::from(len),
    ))
}

impl DfuseFile {
    /// Parses a whole `.dfu` file. Checks the suffix and its CRC first, then
    /// every length in the container; no bytes may be left over.
    pub fn parse(bytes: &[u8]) -> Result<DfuseFile, DfuseError> {
        let (suffix, suffix_len) = parse_suffix(bytes)?;
        if suffix.bcd_dfu != BCD_DFUSE {
            return Err(DfuseError::NotDfuSe(suffix.bcd_dfu));
        }
        let body = bytes
            .get(..bytes.len() - suffix_len)
            .ok_or(DfuseError::TooShort(bytes.len()))?;
        let mut r = Reader {
            bytes: body,
            pos: 0,
        };
        let prefix = r.take(PREFIX_LEN, "the DfuSe header")?;
        if prefix.get(..5) != Some(b"DfuSe".as_slice()) {
            return Err(DfuseError::NoPrefix);
        }
        let version = prefix.get(5).copied().unwrap_or(0);
        if version != 0x01 {
            return Err(DfuseError::PrefixVersion(version));
        }
        // UM0391: DFUImageSize is the file size without the suffix
        // (62,781 for the 62,797-byte 3.0.4 file).
        let stated = u32_at(prefix, 6);
        if usize::try_from(stated).ok() != Some(body.len()) {
            return Err(DfuseError::ImageSize {
                stated,
                actual: body.len(),
            });
        }
        let count = usize::from(prefix.get(10).copied().unwrap_or(0));
        if count == 0 {
            return Err(DfuseError::NoTargets);
        }
        let mut targets = Vec::with_capacity(count);
        for index in 1..=count {
            let t = r.take(TARGET_PREFIX_LEN, "an image header")?;
            if t.get(..6) != Some(b"Target".as_slice()) {
                return Err(DfuseError::TargetSignature(index));
            }
            let alt = t.get(6).copied().unwrap_or(0);
            let named = u32_at(t, 7) != 0;
            let name = named.then(|| {
                let raw = t.get(11..11 + NAME_LEN).unwrap_or(&[]);
                let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
                String::from_utf8_lossy(raw.get(..end).unwrap_or(&[])).into_owned()
            });
            let stated_size = u32_at(t, 266);
            let n = u32_at(t, 270);
            let mut elements = Vec::new();
            let mut actual: u64 = 0;
            for _ in 0..n {
                let h = r.take(ELEMENT_HEADER_LEN, "an element header")?;
                let address = u32_at(h, 0);
                let size = u32_at(h, 4);
                let size_usize =
                    usize::try_from(size).map_err(|_| DfuseError::Truncated("element data"))?;
                if size_usize > r.remaining() {
                    return Err(DfuseError::Truncated("element data"));
                }
                let data = r.take(size_usize, "element data")?.to_vec();
                actual += ELEMENT_HEADER_LEN as u64 + u64::from(size);
                elements.push(Element { address, data });
            }
            if u64::from(stated_size) != actual {
                return Err(DfuseError::TargetSize {
                    index,
                    stated: stated_size,
                    actual,
                });
            }
            targets.push(Target {
                alt,
                name,
                elements,
            });
        }
        if r.remaining() != 0 {
            return Err(DfuseError::Leftover(r.remaining()));
        }
        Ok(DfuseFile { suffix, targets })
    }

    /// Writes the file back out with a fresh image size, target sizes and CRC.
    /// Used to build test files; `suffix.crc` is ignored and recomputed.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"DfuSe");
        out.push(0x01);
        out.extend_from_slice(&[0; 4]); // image size, filled below
        out.push(u8::try_from(self.targets.len()).unwrap_or(u8::MAX));
        for t in &self.targets {
            out.extend_from_slice(b"Target");
            out.push(t.alt);
            out.extend_from_slice(&u32::from(t.name.is_some()).to_le_bytes());
            let mut name = [0u8; NAME_LEN];
            if let Some(n) = &t.name {
                for (d, s) in name.iter_mut().zip(n.bytes()) {
                    *d = s;
                }
            }
            out.extend_from_slice(&name);
            let size: usize = t
                .elements
                .iter()
                .map(|e| ELEMENT_HEADER_LEN + e.data.len())
                .sum();
            out.extend_from_slice(&u32::try_from(size).unwrap_or(u32::MAX).to_le_bytes());
            out.extend_from_slice(
                &u32::try_from(t.elements.len())
                    .unwrap_or(u32::MAX)
                    .to_le_bytes(),
            );
            for e in &t.elements {
                out.extend_from_slice(&e.address.to_le_bytes());
                out.extend_from_slice(
                    &u32::try_from(e.data.len())
                        .unwrap_or(u32::MAX)
                        .to_le_bytes(),
                );
                out.extend_from_slice(&e.data);
            }
        }
        let image = u32::try_from(out.len()).unwrap_or(u32::MAX).to_le_bytes();
        if let Some(slot) = out.get_mut(6..10) {
            slot.copy_from_slice(&image);
        }
        let s = &self.suffix;
        out.extend_from_slice(&s.bcd_device.to_le_bytes());
        out.extend_from_slice(&s.product.to_le_bytes());
        out.extend_from_slice(&s.vendor.to_le_bytes());
        out.extend_from_slice(&s.bcd_dfu.to_le_bytes());
        out.extend_from_slice(b"UFD");
        out.push(SUFFIX_LEN as u8);
        let crc = dfu_crc(&out);
        out.extend_from_slice(&crc.to_le_bytes());
        out
    }
}

/// Recomputes the suffix CRC of an edited file in place (for tests that change
/// a field and want only that check to fail).
pub fn fix_crc(bytes: &mut [u8]) {
    if bytes.len() < 4 {
        return;
    }
    let n = bytes.len() - 4;
    let crc = bytes.get(..n).map(dfu_crc).unwrap_or(0);
    if let Some(slot) = bytes.get_mut(n..) {
        slot.copy_from_slice(&crc.to_le_bytes());
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
    use super::*;
    use proptest::prelude::*;

    pub(crate) const REAL: &[u8] = include_bytes!("../tests/fixtures/duckypad_v3.0.4.dfu");

    pub(crate) fn sample(targets: Vec<Target>) -> DfuseFile {
        DfuseFile {
            suffix: Suffix {
                bcd_device: 0,
                product: 0xDF11,
                vendor: 0x0483,
                bcd_dfu: BCD_DFUSE,
                crc: 0,
            },
            targets,
        }
    }

    pub(crate) fn one(address: u32, data: Vec<u8>) -> Vec<Target> {
        vec![Target {
            alt: 0,
            name: Some("ST...".into()),
            elements: vec![Element { address, data }],
        }]
    }

    #[test]
    fn parses_the_real_3_0_4_file() {
        let f = DfuseFile::parse(REAL).unwrap();
        assert_eq!(REAL.len(), 62_797);
        assert_eq!(
            f.suffix,
            Suffix {
                bcd_device: 0,
                product: 0xDF11,
                vendor: 0x0483,
                bcd_dfu: 0x011A,
                crc: 0xD5A5_C9F0
            }
        );
        assert_eq!(f.targets.len(), 1);
        let t = &f.targets[0];
        assert_eq!((t.alt, t.name.as_deref()), (0, Some("ST...")));
        assert_eq!(t.elements.len(), 1);
        assert_eq!(t.elements[0].address, 0x0800_0000);
        assert_eq!(t.elements[0].data.len(), 62_488);
    }

    #[test]
    fn round_trips() {
        // The real file's name field has bytes after the name's terminating
        // zero, which `to_bytes` writes as zeros; everything else matches.
        let f = DfuseFile::parse(REAL).unwrap();
        let again = f.to_bytes();
        assert_eq!(again.len(), REAL.len());
        assert_eq!(again[..22], REAL[..22]);
        assert_eq!(
            again[PREFIX_LEN + 266..again.len() - 4],
            REAL[PREFIX_LEN + 266..REAL.len() - 4]
        );
        assert_eq!(DfuseFile::parse(&again).unwrap().targets, f.targets);
    }

    #[test]
    fn crc_mismatch() {
        let mut b = REAL.to_vec();
        b[500] ^= 0x01;
        assert!(matches!(
            DfuseFile::parse(&b),
            Err(DfuseError::CrcMismatch {
                stored: 0xD5A5_C9F0,
                ..
            })
        ));
    }

    #[test]
    fn structural_errors() {
        let good = sample(one(0x0800_0000, vec![1, 2, 3, 4])).to_bytes();
        assert!(DfuseFile::parse(&good).is_ok());

        let mut b = good.clone();
        b[0] = b'X';
        fix_crc(&mut b);
        assert_eq!(DfuseFile::parse(&b), Err(DfuseError::NoPrefix));

        let mut b = good.clone();
        b[5] = 2;
        fix_crc(&mut b);
        assert_eq!(DfuseFile::parse(&b), Err(DfuseError::PrefixVersion(2)));

        let mut b = good.clone();
        b[6] = b[6].wrapping_add(1);
        fix_crc(&mut b);
        assert!(matches!(
            DfuseFile::parse(&b),
            Err(DfuseError::ImageSize { .. })
        ));

        let mut b = good.clone();
        b[10] = 0;
        fix_crc(&mut b);
        assert_eq!(DfuseFile::parse(&b), Err(DfuseError::NoTargets));

        let mut b = good.clone();
        b[PREFIX_LEN] = b'X';
        fix_crc(&mut b);
        assert_eq!(DfuseFile::parse(&b), Err(DfuseError::TargetSignature(1)));

        // Target size that does not match its elements.
        let mut b = good.clone();
        b[PREFIX_LEN + 266] = b[PREFIX_LEN + 266].wrapping_add(1);
        fix_crc(&mut b);
        assert!(matches!(
            DfuseFile::parse(&b),
            Err(DfuseError::TargetSize { index: 1, .. })
        ));

        // Element longer than the file.
        let mut b = good.clone();
        let size_at = PREFIX_LEN + TARGET_PREFIX_LEN + 4;
        b[size_at] = 200;
        fix_crc(&mut b);
        assert_eq!(
            DfuseFile::parse(&b),
            Err(DfuseError::Truncated("element data"))
        );

        // Two targets announced, one present.
        let mut b = good.clone();
        b[10] = 2;
        fix_crc(&mut b);
        assert_eq!(
            DfuseFile::parse(&b),
            Err(DfuseError::Truncated("an image header"))
        );

        // Bytes after the last image: grow the stated image size to match.
        let mut f = good[..good.len() - SUFFIX_LEN].to_vec();
        f.extend_from_slice(&[0xEE; 3]);
        let n = u32::try_from(f.len()).unwrap().to_le_bytes();
        f[6..10].copy_from_slice(&n);
        f.extend_from_slice(&good[good.len() - SUFFIX_LEN..]);
        fix_crc(&mut f);
        assert_eq!(DfuseFile::parse(&f), Err(DfuseError::Leftover(3)));

        // A plain DFU 1.0 suffix.
        let mut b = good.clone();
        let n = b.len();
        b[n - 10..n - 8].copy_from_slice(&0x0100u16.to_le_bytes());
        fix_crc(&mut b);
        assert_eq!(DfuseFile::parse(&b), Err(DfuseError::NotDfuSe(0x0100)));

        // Missing signature and short suffix length.
        let mut b = good.clone();
        let n = b.len();
        b[n - 7] = b'X';
        assert_eq!(DfuseFile::parse(&b), Err(DfuseError::NoSuffix));
        let mut b = good.clone();
        let n = b.len();
        b[n - 5] = 10;
        fix_crc(&mut b);
        assert_eq!(DfuseFile::parse(&b), Err(DfuseError::SuffixLength(10)));
    }

    #[test]
    fn several_targets_and_elements_parse() {
        let f = sample(vec![
            Target {
                alt: 0,
                name: None,
                elements: vec![
                    Element {
                        address: 0x0800_0000,
                        data: vec![1; 10],
                    },
                    Element {
                        address: 0x0800_8000,
                        data: vec![2; 3],
                    },
                ],
            },
            Target {
                alt: 1,
                name: Some("Option Bytes".into()),
                elements: vec![],
            },
        ]);
        let back = DfuseFile::parse(&f.to_bytes()).unwrap();
        assert_eq!(back.targets, f.targets);
    }

    #[test]
    fn truncations_never_panic() {
        for n in 0..REAL.len() {
            let r = DfuseFile::parse(&REAL[..n]);
            assert!(r.is_err(), "truncated to {n} parsed");
        }
        let small = sample(one(0x0800_0000, vec![7; 40])).to_bytes();
        for n in 0..small.len() {
            let mut b = small[..n].to_vec();
            fix_crc(&mut b);
            let _ = DfuseFile::parse(&b);
        }
    }

    proptest! {
        #[test]
        fn random_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
            let _ = DfuseFile::parse(&bytes);
        }

        #[test]
        fn random_bytes_with_valid_crc_never_panic(mut bytes in proptest::collection::vec(any::<u8>(), 16..1024)) {
            let n = bytes.len();
            bytes[n - 8..n - 5].copy_from_slice(b"UFD");
            bytes[n - 5] = 16;
            bytes[n - 10..n - 8].copy_from_slice(&BCD_DFUSE.to_le_bytes());
            fix_crc(&mut bytes);
            let _ = DfuseFile::parse(&bytes);
        }

        #[test]
        fn built_files_round_trip(data in proptest::collection::vec(any::<u8>(), 0..600), addr in any::<u32>()) {
            let f = sample(one(addr, data));
            let back = DfuseFile::parse(&f.to_bytes()).unwrap();
            prop_assert_eq!(back.targets, f.targets);
        }
    }
}
