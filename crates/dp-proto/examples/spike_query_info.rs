//! DPS-004 spike: open the duckyPad (2020) command interface without sudo and
//! send query-info. Read-only: sends only command 0x00 (GET_INFO).
//!
//! Run: `cargo run -p dp-proto --example spike_query_info`

#![allow(clippy::print_stdout)]

use dp_proto::hid::{HidTransport, list_candidates, new_api};
use dp_proto::transport::{DEFAULT_REPLY_TIMEOUT, transact};
use dp_proto::{Request, Status};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut api = new_api()?;
    #[cfg(target_os = "macos")]
    {
        // `--exclusive` repeats the test the way the official tools open devices.
        if std::env::args().any(|a| a == "--exclusive") {
            api.set_open_exclusive(true);
        }
        println!("open exclusive: {}", api.get_open_exclusive());
    }

    for d in api.device_list().filter(|d| d.vendor_id() == dp_proto::VID) {
        println!(
            "seen: {:04x}:{:04x} if={} page={:#06x} usage={:#06x} product={:?}",
            d.vendor_id(),
            d.product_id(),
            d.interface_number(),
            d.usage_page(),
            d.usage(),
            d.product_string()
        );
    }

    let candidates = list_candidates(&mut api)?;
    println!("command-interface candidates: {}", candidates.len());
    for c in &candidates {
        print!("{:?} usage={:#06x}: ", c.path, c.usage);
        let mut t = match HidTransport::open(&api, c) {
            Ok(t) => t,
            Err(e) => {
                println!("open failed: {e}");
                continue;
            }
        };
        #[cfg(target_os = "macos")]
        println!("opened; exclusive={:?}", t.is_open_exclusive());
        match transact(&mut t, &Request::GetInfo, DEFAULT_REPLY_TIMEOUT) {
            Ok(r) if r.status() == Status::Ok => {
                let i = r.device_info()?;
                println!(
                    "OK fw={} model={} serial={} profile={} sleeping={} rtc_valid={} utc_offset={} unix={}",
                    i.firmware,
                    i.model,
                    i.serial(),
                    i.current_profile,
                    i.is_sleeping,
                    i.is_rtc_valid,
                    i.utc_offset_minutes,
                    i.unix_time
                );
            }
            Ok(r) => println!("status {:?}", r.status()),
            Err(e) => println!("error: {e}"),
        }
    }
    Ok(())
}
