//! Checks that a DfuSe file is a duckyPad (2020) firmware image the app can
//! flash (DPS-131).
//!
//! Memory map from the firmware 3.0.4 Keil project
//! (`firmware/evo/MDK-ARM`, Device STM32F072C8Tx): flash (IROM)
//! 0x08000000-0x0800FFFF, RAM (IRAM) 0x20000000-0x20003FFF.

use std::ops::RangeInclusive;

use thiserror::Error;

use crate::dfuse::{DfuseError, DfuseFile};
use crate::version::{self, Version};
use crate::{BOOTLOADER_PID, BOOTLOADER_VID};

pub const FLASH_START: u32 = 0x0800_0000;
/// One past the last flash byte (64 KB).
pub const FLASH_END: u32 = 0x0801_0000;
pub const RAM_START: u32 = 0x2000_0000;
/// One past the last RAM byte (16 KB). An initial stack pointer may equal it.
pub const RAM_END: u32 = 0x2000_4000;

/// A checked firmware image, ready to flash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirmwareImage {
    pub version: Version,
    /// File name it came from, `duckypad_v<version>.dfu`.
    pub name: String,
    /// Flash address of the payload (always [`FLASH_START`]).
    pub address: u32,
    pub payload: Vec<u8>,
    pub file_len: usize,
    pub crc: u32,
}

/// Why a file cannot be flashed. The text is shown on the screen as is.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ImageError {
    #[error("{0}")]
    Dfuse(#[from] DfuseError),
    #[error(
        "The file name {0:?} does not say which version it is. Firmware files are named duckypad_v<version>.dfu, for example duckypad_v3.0.4.dfu."
    )]
    FileName(String),
    #[error(
        "The file is for USB device {vendor:04X}:{product:04X}, not the duckyPad's bootloader (0483:DF11)."
    )]
    WrongUsbId { vendor: u16, product: u16 },
    #[error("The file holds {0} images; duckyPad firmware has exactly one.")]
    TargetCount(usize),
    #[error("The image is for alternate setting {0}; duckyPad firmware uses 0 (internal flash).")]
    AltSetting(u8),
    #[error("The image has {0} parts; duckyPad firmware has exactly one.")]
    ElementCount(usize),
    #[error("The image starts at {0:#010X}; duckyPad firmware starts at 0x08000000.")]
    Address(u32),
    #[error("The image is empty.")]
    Empty,
    #[error("The image is {0} bytes; the duckyPad's flash holds 65,536.")]
    TooLarge(usize),
    #[error(
        "This is not a duckyPad (STM32F072) firmware image: its start-up values ({sp:#010X}, {reset:#010X}) do not fit the duckyPad's memory."
    )]
    VectorTable { sp: u32, reset: u32 },
    #[error(
        "Firmware {version} is outside the range this app supports ({min} to {max}), so the app could not write profiles to the duckyPad afterwards."
    )]
    Unsupported {
        version: Version,
        min: Version,
        max: Version,
    },
}

impl FirmwareImage {
    /// Parses and checks `bytes` named `name`. `supported` is the app's
    /// firmware range (`dp_device::SUPPORTED_FIRMWARE`).
    pub fn from_file(
        name: &str,
        bytes: &[u8],
        supported: &RangeInclusive<Version>,
    ) -> Result<FirmwareImage, ImageError> {
        let file = DfuseFile::parse(bytes)?;
        let s = &file.suffix;
        if (s.vendor, s.product) != (BOOTLOADER_VID, BOOTLOADER_PID) {
            return Err(ImageError::WrongUsbId {
                vendor: s.vendor,
                product: s.product,
            });
        }
        let [target] = file.targets.as_slice() else {
            return Err(ImageError::TargetCount(file.targets.len()));
        };
        if target.alt != 0 {
            return Err(ImageError::AltSetting(target.alt));
        }
        let [element] = target.elements.as_slice() else {
            return Err(ImageError::ElementCount(target.elements.len()));
        };
        if element.address != FLASH_START {
            return Err(ImageError::Address(element.address));
        }
        let len = element.data.len();
        if len == 0 {
            return Err(ImageError::Empty);
        }
        let end = u64::from(FLASH_START) + len as u64;
        if end > u64::from(FLASH_END) {
            return Err(ImageError::TooLarge(len));
        }
        check_vector_table(&element.data)?;
        let version = version::from_file_name(base_name(name))
            .ok_or_else(|| ImageError::FileName(base_name(name).to_string()))?;
        if !supported.contains(&version) {
            return Err(ImageError::Unsupported {
                version,
                min: *supported.start(),
                max: *supported.end(),
            });
        }
        tracing::info!(target: "dfu.image.checked", %version, bytes = bytes.len(), crc = s.crc);
        Ok(FirmwareImage {
            version,
            name: base_name(name).to_string(),
            address: element.address,
            payload: element.data.clone(),
            file_len: bytes.len(),
            crc: s.crc,
        })
    }

    /// One line for the screen: `62,797 bytes, DfuSe, CRC OK`.
    pub fn summary(&self) -> String {
        format!("{} bytes, DfuSe, CRC OK", thousands(self.file_len))
    }
}

/// The last path component, so a full path can be passed.
fn base_name(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

/// Cortex-M images start with the initial stack pointer and the reset vector
/// (ARMv6-M vector table). On the duckyPad the stack lives in RAM and the reset
/// handler in this image, with the Thumb bit set.
fn check_vector_table(data: &[u8]) -> Result<(), ImageError> {
    let word = |i: usize| match data.get(i..i + 4) {
        Some(&[a, b, c, d]) => Some(u32::from_le_bytes([a, b, c, d])),
        _ => None,
    };
    let (Some(sp), Some(reset)) = (word(0), word(4)) else {
        return Err(ImageError::VectorTable { sp: 0, reset: 0 });
    };
    let image_end = u64::from(FLASH_START) + data.len() as u64;
    let sp_ok = sp > RAM_START && sp <= RAM_END && sp % 4 == 0;
    let handler = u64::from(reset & !1);
    let reset_ok = reset & 1 == 1 && handler >= u64::from(FLASH_START) && handler < image_end;
    if sp_ok && reset_ok {
        Ok(())
    } else {
        Err(ImageError::VectorTable { sp, reset })
    }
}

/// `62797` → `62,797`.
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
    use super::*;
    use crate::dfuse::tests::{REAL, one, sample};
    use crate::dfuse::{Element, Target, fix_crc};

    pub(crate) const RANGE: RangeInclusive<Version> = Version {
        major: 3,
        minor: 0,
        patch: 0,
    }..=Version {
        major: 3,
        minor: 10,
        patch: 0,
    };
    const NAME: &str = "duckypad_v3.0.4.dfu";

    /// A small valid image: vector table then filler.
    pub(crate) fn tiny_payload(len: usize) -> Vec<u8> {
        let mut p = vec![0x5A; len.max(8)];
        p[0..4].copy_from_slice(&0x2000_3858u32.to_le_bytes());
        p[4..8].copy_from_slice(&0x0800_0005u32.to_le_bytes());
        p
    }

    pub(crate) fn real_image() -> FirmwareImage {
        FirmwareImage::from_file(NAME, REAL, &RANGE).unwrap()
    }

    #[test]
    fn real_3_0_4_file() {
        let img = real_image();
        assert_eq!(img.version.to_string(), "3.0.4");
        assert_eq!(img.address, 0x0800_0000);
        assert_eq!(img.payload.len(), 62_488);
        assert_eq!(img.crc, 0xD5A5_C9F0);
        assert_eq!(img.file_len, 62_797);
        assert_eq!(img.summary(), "62,797 bytes, DfuSe, CRC OK");
        // A full path works too.
        let img2 = FirmwareImage::from_file("/Users/n/Downloads/duckypad_v3.0.4.dfu", REAL, &RANGE)
            .unwrap();
        assert_eq!(img2.name, NAME);
    }

    #[test]
    fn wrong_usb_id() {
        let mut b = REAL.to_vec();
        let n = b.len();
        b[n - 14..n - 12].copy_from_slice(&0xDF12u16.to_le_bytes());
        fix_crc(&mut b);
        assert_eq!(
            FirmwareImage::from_file(NAME, &b, &RANGE),
            Err(ImageError::WrongUsbId {
                vendor: 0x0483,
                product: 0xDF12
            })
        );
    }

    #[test]
    fn damaged_file_is_refused() {
        let mut b = REAL.to_vec();
        b[1000] ^= 0x80;
        assert!(matches!(
            FirmwareImage::from_file(NAME, &b, &RANGE),
            Err(ImageError::Dfuse(DfuseError::CrcMismatch { .. }))
        ));
    }

    #[test]
    fn outside_flash() {
        let f = sample(one(0x0800_8000, tiny_payload(64))).to_bytes();
        assert_eq!(
            FirmwareImage::from_file(NAME, &f, &RANGE),
            Err(ImageError::Address(0x0800_8000))
        );
        let f = sample(one(FLASH_START, tiny_payload(65_537))).to_bytes();
        assert_eq!(
            FirmwareImage::from_file(NAME, &f, &RANGE),
            Err(ImageError::TooLarge(65_537))
        );
        // Exactly 64 KB fits.
        let f = sample(one(FLASH_START, tiny_payload(65_536))).to_bytes();
        assert!(FirmwareImage::from_file(NAME, &f, &RANGE).is_ok());
    }

    #[test]
    fn bad_vector_table() {
        let mut p = tiny_payload(64);
        p[0..4].copy_from_slice(&0x3000_0000u32.to_le_bytes());
        let f = sample(one(FLASH_START, p)).to_bytes();
        assert!(matches!(
            FirmwareImage::from_file(NAME, &f, &RANGE),
            Err(ImageError::VectorTable {
                sp: 0x3000_0000,
                ..
            })
        ));
        // Reset vector without the Thumb bit, or outside the image.
        for reset in [0x0800_0004u32, 0x0801_0001, 0x2000_0001] {
            let mut p = tiny_payload(64);
            p[4..8].copy_from_slice(&reset.to_le_bytes());
            let f = sample(one(FLASH_START, p)).to_bytes();
            assert!(
                matches!(
                    FirmwareImage::from_file(NAME, &f, &RANGE),
                    Err(ImageError::VectorTable { .. })
                ),
                "{reset:#x}"
            );
        }
        // Stack pointer at the very top of RAM is fine.
        let mut p = tiny_payload(64);
        p[0..4].copy_from_slice(&RAM_END.to_le_bytes());
        let f = sample(one(FLASH_START, p)).to_bytes();
        assert!(FirmwareImage::from_file(NAME, &f, &RANGE).is_ok());
        // Too short for a vector table.
        let f = sample(one(FLASH_START, vec![1, 2, 3])).to_bytes();
        assert!(matches!(
            FirmwareImage::from_file(NAME, &f, &RANGE),
            Err(ImageError::VectorTable { .. })
        ));
    }

    #[test]
    fn version_out_of_range() {
        assert_eq!(
            FirmwareImage::from_file("duckypad_v4.0.0.dfu", REAL, &RANGE),
            Err(ImageError::Unsupported {
                version: Version {
                    major: 4,
                    minor: 0,
                    patch: 0
                },
                min: *RANGE.start(),
                max: *RANGE.end()
            })
        );
        assert!(matches!(
            FirmwareImage::from_file("duckypad_v2.4.0.dfu", REAL, &RANGE),
            Err(ImageError::Unsupported { .. })
        ));
        assert!(matches!(
            FirmwareImage::from_file("firmware.dfu", REAL, &RANGE),
            Err(ImageError::FileName(n)) if n == "firmware.dfu"
        ));
    }

    #[test]
    fn shape_errors() {
        let e = |a: u32| Element {
            address: a,
            data: tiny_payload(16),
        };
        let two_targets = sample(vec![
            Target {
                alt: 0,
                name: None,
                elements: vec![e(FLASH_START)],
            },
            Target {
                alt: 1,
                name: None,
                elements: vec![],
            },
        ]);
        assert_eq!(
            FirmwareImage::from_file(NAME, &two_targets.to_bytes(), &RANGE),
            Err(ImageError::TargetCount(2))
        );
        let alt1 = sample(vec![Target {
            alt: 1,
            name: None,
            elements: vec![e(FLASH_START)],
        }]);
        assert_eq!(
            FirmwareImage::from_file(NAME, &alt1.to_bytes(), &RANGE),
            Err(ImageError::AltSetting(1))
        );
        let two_elements = sample(vec![Target {
            alt: 0,
            name: None,
            elements: vec![e(FLASH_START), e(0x0800_8000)],
        }]);
        assert_eq!(
            FirmwareImage::from_file(NAME, &two_elements.to_bytes(), &RANGE),
            Err(ImageError::ElementCount(2))
        );
        let empty = sample(one(FLASH_START, vec![]));
        assert_eq!(
            FirmwareImage::from_file(NAME, &empty.to_bytes(), &RANGE),
            Err(ImageError::Empty)
        );
    }

    #[test]
    fn thousands_separator() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1000), "1,000");
        assert_eq!(thousands(62_797), "62,797");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }
}
