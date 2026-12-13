//! The DfuSe memory layout an STM32 bootloader reports as the name of its DFU
//! alternate setting, for example `@Internal Flash  /0x08000000/064*0002Kg`.
//!
//! Read as dfu-util does (`src/dfuse_mem.c`, `parse_memory_layout`): a name
//! after `@`, then one or more `/0x<address>/` groups, each with
//! comma-separated runs `<count>*<size><unit><type>`. Units: ` ` or `B`
//! (bytes), `K`, `M`. Type letters `a` to `g` carry three bits
//! (`src/dfuse_mem.h`): 1 readable, 2 erasable, 4 writable. Runs in a group
//! follow each other in memory.

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub start: u32,
    pub page_size: u32,
    pub pages: u32,
    pub readable: bool,
    pub erasable: bool,
    pub writable: bool,
}

impl Segment {
    /// One past the last byte.
    pub fn end(&self) -> u64 {
        u64::from(self.start) + u64::from(self.page_size) * u64::from(self.pages)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub name: String,
    pub segments: Vec<Segment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LayoutError {
    #[error("The bootloader's memory description {0:?} could not be read.")]
    Unreadable(String),
    #[error(
        "The firmware ({len} bytes at {start:#010X}) does not fit the bootloader's writable flash."
    )]
    DoesNotFit { start: u32, len: usize },
}

/// Parses a DfuSe alternate-setting name.
pub fn parse(text: &str) -> Result<Layout, LayoutError> {
    let bad = || LayoutError::Unreadable(text.to_string());
    let rest = text.strip_prefix('@').ok_or_else(bad)?;
    let (name, mut rest) = rest.split_once('/').ok_or_else(bad)?;
    let mut segments = Vec::new();
    // `rest` now starts at an address: "0x08000000/064*0002Kg[/0x.../...]".
    loop {
        let hex = rest
            .strip_prefix("0x")
            .or_else(|| rest.strip_prefix("0X"))
            .ok_or_else(bad)?;
        let (addr, runs) = hex.split_once('/').ok_or_else(bad)?;
        let mut address = u32::from_str_radix(addr, 16).map_err(|_| bad())?;
        // Runs end at the next '/' (another address group) or the end.
        let (runs, next) = match runs.split_once('/') {
            Some((r, n)) => (r, Some(n)),
            None => (runs, None),
        };
        for run in runs.split(',') {
            let seg = parse_run(run.trim_end(), address).ok_or_else(bad)?;
            let end = seg.end();
            address = u32::try_from(end).map_err(|_| bad())?;
            segments.push(seg);
        }
        match next {
            Some(n) if !n.trim().is_empty() => rest = n,
            _ => break,
        }
    }
    if segments.is_empty() {
        return Err(bad());
    }
    Ok(Layout {
        name: name.trim_end().to_string(),
        segments,
    })
}

/// `064*0002Kg` at `start`.
fn parse_run(run: &str, start: u32) -> Option<Segment> {
    let (count, size) = run.split_once('*')?;
    let count: u32 = count.trim().parse().ok()?;
    let digits = size.bytes().take_while(u8::is_ascii_digit).count();
    let (num, tail) = size.split_at(digits);
    let num: u32 = num.parse().ok()?;
    let mut chars = tail.chars();
    let unit = chars.next()?;
    let ty = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let mult = match unit {
        ' ' | 'B' => 1,
        'K' => 1024,
        'M' => 1024 * 1024,
        _ => return None,
    };
    if !('a'..='g').contains(&ty) {
        return None;
    }
    let bits = (ty as u32) & 7;
    let page_size = num.checked_mul(mult)?;
    if page_size == 0 || count == 0 {
        return None;
    }
    Some(Segment {
        start,
        page_size,
        pages: count,
        readable: bits & 1 != 0,
        erasable: bits & 2 != 0,
        writable: bits & 4 != 0,
    })
}

impl Layout {
    /// The segment `len` bytes at `start` must sit in: erasable, writable, and
    /// starting exactly at `start`. dfu-core erases page by page from the
    /// download address using the page sizes it is given, so the image must
    /// begin on the segment's first page.
    pub fn fit(&self, start: u32, len: usize) -> Result<&Segment, LayoutError> {
        let end = u64::from(start) + len as u64;
        self.segments
            .iter()
            .find(|s| s.start == start && s.erasable && s.writable && end <= s.end() && len > 0)
            .ok_or(LayoutError::DoesNotFit { start, len })
    }
}

/// Number of pages covering `len` bytes.
pub fn pages_for(len: usize, page_size: u32) -> u32 {
    let p = u64::from(page_size.max(1));
    u32::try_from((len as u64).div_ceil(p)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    #[test]
    fn stm32f0_style_flash() {
        let l = parse("@Internal Flash  /0x08000000/064*0002Kg").unwrap();
        assert_eq!(l.name, "Internal Flash");
        assert_eq!(
            l.segments,
            vec![Segment {
                start: 0x0800_0000,
                page_size: 2048,
                pages: 64,
                readable: true,
                erasable: true,
                writable: true
            }]
        );
        assert_eq!(l.segments[0].end(), 0x0802_0000);
    }

    #[test]
    fn several_runs_and_groups() {
        let l = parse("@Internal Flash  /0x08000000/04*016Kg,01*064Kg,07*128Kg").unwrap();
        let starts: Vec<u32> = l.segments.iter().map(|s| s.start).collect();
        assert_eq!(starts, vec![0x0800_0000, 0x0801_0000, 0x0802_0000]);
        assert_eq!(l.segments[2].pages, 7);

        let l = parse("@Option Bytes  /0x1FFFF800/01*016 e").unwrap();
        let s = &l.segments[0];
        assert_eq!(
            (s.page_size, s.readable, s.erasable, s.writable),
            (16, true, false, true)
        );

        let l = parse("@Flash/0x08000000/2*1Ka/0x20000000/1*4Kg").unwrap();
        assert_eq!(l.segments.len(), 2);
        assert_eq!(l.segments[1].start, 0x2000_0000);
        assert!(!l.segments[0].writable);
    }

    #[test]
    fn unreadable_names() {
        for bad in [
            "",
            "Internal Flash",
            "@Internal Flash",
            "@Flash/08000000/64*2Kg",
            "@Flash/0x08000000/",
            "@Flash/0x08000000/64*2Kz",
            "@Flash/0x08000000/64*2Xg",
            "@Flash/0x08000000/64*2K",
            "@Flash/0x08000000/0*2Kg",
            "@Flash/0x08000000/64*0Kg",
            "@Flash/0xZZ/64*2Kg",
            "@Flash/0xFFFFFFFF/64*2Kg",
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn fit_rules() {
        let l = parse("@Internal Flash  /0x08000000/064*0002Kg").unwrap();
        assert!(l.fit(0x0800_0000, 62_488).is_ok());
        assert!(l.fit(0x0800_0000, 131_072).is_ok());
        assert!(l.fit(0x0800_0000, 131_073).is_err());
        assert!(l.fit(0x0800_0800, 100).is_err(), "must start the segment");
        assert!(l.fit(0x0800_0000, 0).is_err());
        let small = parse("@Internal Flash  /0x08000000/016*0002Kg").unwrap();
        assert_eq!(
            small.fit(0x0800_0000, 62_488),
            Err(LayoutError::DoesNotFit {
                start: 0x0800_0000,
                len: 62_488
            })
        );
        let ro = parse("@Internal Flash  /0x08000000/064*0002Ka").unwrap();
        assert!(ro.fit(0x0800_0000, 10).is_err(), "read-only flash");
    }

    #[test]
    fn page_counts() {
        assert_eq!(pages_for(62_488, 2048), 31);
        assert_eq!(pages_for(2048, 2048), 1);
        assert_eq!(pages_for(2049, 2048), 2);
        assert_eq!(pages_for(0, 2048), 0);
    }
}
