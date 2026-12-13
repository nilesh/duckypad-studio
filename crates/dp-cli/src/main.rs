//! `dp-cli`: duckyPad (2020) from the terminal (E6).

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use dp_device::{Connector, DeviceHandle, Timing};
use dp_model::{Card, ProfileName, Severity};
use dp_sync::{BackupStore, Plan, SaveOutcome, SaveProgress, SyncError};

#[derive(Debug, Parser)]
#[command(name = "dp-cli", version, about = "duckyPad (2020) command line")]
struct Cli {
    /// Backup folder (default: ~/Library/Application Support/duckyPad Studio/backups).
    #[arg(long, global = true)]
    backups: Option<PathBuf>,
    /// More log output (repeat for more).
    #[arg(short, long, global = true, action = clap::ArgAction::Count)]
    verbose: u8,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Show firmware, serial and current profile.
    Info,
    /// Switch to a profile by number or exact name.
    Goto { profile: String },
    /// Next profile.
    Next,
    /// Previous profile.
    Prev,
    /// Copy the whole card into a new backup (and optionally a folder). Read-only.
    Dump {
        /// Also write the card files here.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Show what writing card folder B over card folder A would change.
    Diff { a: PathBuf, b: PathBuf },
    /// Check a card folder against the duckyPad (2020) limits.
    Validate { dir: PathBuf },
    /// Write a card folder to the device: backup, plan, confirm, write, verify.
    Push {
        dir: PathBuf,
        /// Skip the yes/no question (folder deletes still need --allow-folder-delete).
        #[arg(long)]
        yes: bool,
        /// Allow the plan to delete whole profile folders.
        #[arg(long)]
        allow_folder_delete: bool,
        /// Write the folder's .dsb files as they are instead of recompiling.
        #[arg(long)]
        no_compile: bool,
    },
    /// Compile a duckyScript file to bytecode (DSVM 2). Offline.
    Compile {
        input: PathBuf,
        /// Write the bytecode here.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Compile as a key script (configurator prologue, USE_STDLIB/USE_UH).
        #[arg(long)]
        key: bool,
        /// Key option "press any key to abort" (with --key).
        #[arg(long)]
        allow_abort: bool,
        /// Key option "don't repeat" (with --key).
        #[arg(long)]
        dont_repeat: bool,
        /// user_header.txt for USE_UH (with --key).
        #[arg(long)]
        user_header: Option<PathBuf>,
    },
    /// List backups of the connected device.
    Backups {
        #[arg(long)]
        serial: Option<String>,
    },
    /// Finish a save that was interrupted (for example by unplugging).
    Resume,
    /// Firmware: check files, list releases, find the bootloader, flash (E11).
    Dfu {
        #[command(subcommand)]
        command: DfuCommand,
    },
}

#[derive(Debug, Subcommand)]
enum DfuCommand {
    /// Check a firmware file (duckypad_v<version>.dfu) without flashing. Offline.
    Inspect { file: PathBuf },
    /// List the firmware releases on GitHub.
    List,
    /// List connected devices in DFU mode (STM32 bootloader, USB 0483:DF11).
    Devices,
    /// Flash a firmware file: back up the card, wait for DFU mode, ask you to
    /// type the version, flash, and check the version after the restart.
    Flash {
        file: PathBuf,
        /// Flash without a card backup (only when the duckyPad is already in DFU mode).
        #[arg(long)]
        no_backup: bool,
        /// Seconds to wait for DFU mode.
        #[arg(long, default_value_t = 120)]
        wait: u64,
    },
}

/// Finds and opens STM32 bootloaders; a simulator stands in for it in tests.
trait DfuBackend {
    /// Locations of the bootloaders connected now.
    fn scan(&self) -> Result<Vec<String>, String>;
    fn open(&self) -> Result<Box<dyn dp_dfu::transport::Transport + '_>, String>;
}

struct RealDfu;

impl DfuBackend for RealDfu {
    fn scan(&self) -> Result<Vec<String>, String> {
        dp_dfu::detect::bootloaders()
            .map(|v| v.into_iter().map(|b| b.location).collect())
            .map_err(|e| e.to_string())
    }
    fn open(&self) -> Result<Box<dyn dp_dfu::transport::Transport + '_>, String> {
        let info = dp_dfu::detect::single().map_err(|e| e.to_string())?;
        let t = dp_dfu::transport::NusbTransport::open(&info, 0).map_err(|e| e.to_string())?;
        Ok(Box::new(t))
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let level = match cli.verbose {
        0 => "warn",
        1 => "info",
        2 => "debug",
        _ => "trace",
    };
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new(format!("dp_={level}")))
        .with_writer(std::io::stderr)
        .init();
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut out = std::io::stdout();
    match run(
        cli,
        connector(),
        Timing::default(),
        &RealDfu,
        &mut out,
        &mut input,
    ) {
        Ok(code) => code,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(feature = "hid")]
fn connector() -> Box<dyn Connector> {
    Box::new(dp_device::HidConnector::new())
}

#[cfg(not(feature = "hid"))]
fn connector() -> Box<dyn Connector> {
    struct None_;
    impl Connector for None_ {
        fn list(&mut self) -> Result<Vec<dp_device::Found>, dp_device::DeviceError> {
            Ok(Vec::new())
        }
        fn open(
            &mut self,
            _: &dp_device::Found,
        ) -> Result<Box<dyn dp_proto::transport::Transport>, dp_device::DeviceError> {
            Err(dp_device::DeviceError::NotFound)
        }
    }
    Box::new(None_)
}

type Res<T> = Result<T, Box<dyn std::error::Error>>;

fn store(cli_backups: Option<PathBuf>) -> Res<BackupStore> {
    let root = cli_backups
        .or_else(BackupStore::default_root)
        .ok_or("cannot find a backup folder; pass --backups")?;
    Ok(BackupStore::new(root))
}

fn run(
    cli: Cli,
    connector: Box<dyn Connector>,
    timing: Timing,
    dfu: &dyn DfuBackend,
    out: &mut dyn Write,
    input: &mut dyn BufRead,
) -> Res<ExitCode> {
    // Offline commands first: they never open the device.
    match &cli.command {
        Command::Dfu {
            command: DfuCommand::Inspect { file },
        } => {
            let bytes = std::fs::read(file)?;
            let name = file.to_string_lossy();
            return match dp_dfu::FirmwareImage::from_file(
                &name,
                &bytes,
                &dp_device::SUPPORTED_FIRMWARE,
            ) {
                Ok(img) => {
                    writeln!(out, "{}: firmware {}", img.name, img.version)?;
                    writeln!(out, "  {}", img.summary())?;
                    writeln!(
                        out,
                        "  {} bytes at {:#010X}, CRC {:#010X}",
                        img.payload.len(),
                        img.address,
                        img.crc
                    )?;
                    Ok(ExitCode::SUCCESS)
                }
                Err(e) => {
                    writeln!(out, "Not flashable: {e}")?;
                    Ok(ExitCode::FAILURE)
                }
            };
        }
        Command::Dfu {
            command: DfuCommand::List,
        } => {
            let releases = dp_dfu::catalogue::fetch_releases(&dp_dfu::fetch::Curl)?;
            for r in &releases {
                writeln!(out, "{}  {:>7} bytes  {}", r.version, r.size, r.name)?;
            }
            match dp_dfu::catalogue::latest(&releases) {
                Some(r) => writeln!(out, "Latest: {}", r.version)?,
                None => writeln!(out, "No firmware files found.")?,
            }
            return Ok(ExitCode::SUCCESS);
        }
        Command::Dfu {
            command: DfuCommand::Devices,
        } => {
            let found = dfu.scan()?;
            if found.is_empty() {
                writeln!(out, "No device in DFU mode (USB 0483:DF11).")?;
            }
            for l in found {
                writeln!(out, "STM32 bootloader at {l}")?;
            }
            return Ok(ExitCode::SUCCESS);
        }
        Command::Diff { a, b } => {
            let plan = dp_sync::plan(&Card::from_dir(a)?, &Card::from_dir(b)?);
            print_plan(out, &plan)?;
            return Ok(ExitCode::SUCCESS);
        }
        Command::Compile {
            input,
            out: dest,
            key,
            allow_abort,
            dont_repeat,
            user_header,
        } => {
            let src = std::fs::read_to_string(input)?;
            let result = if *key {
                let header = match user_header {
                    Some(p) => Some(std::fs::read_to_string(p)?),
                    None => None,
                };
                let imports = dp_script::ImportSources::configurator(header.as_deref());
                dp_script::compile_key_detailed(
                    &src,
                    dp_script::KeyFlags {
                        allow_abort: *allow_abort,
                        dont_repeat: *dont_repeat,
                    },
                    Some(&imports),
                )
            } else {
                dp_script::compile(&src).map(|bytes| dp_script::Compiled {
                    bytes,
                    user_globals: 0,
                })
            };
            for l in dp_script::lint(&src) {
                writeln!(out, "line {}: {:?}: {}", l.line, l.level, l.message)?;
            }
            match result {
                Ok(c) => {
                    for l in dp_script::check_2020_limits(&c) {
                        writeln!(out, "{:?}: {}", l.level, l.message)?;
                    }
                    writeln!(out, "{} bytes", c.bytes.len())?;
                    if let Some(p) = dest {
                        std::fs::write(p, &c.bytes)?;
                    }
                    return Ok(ExitCode::SUCCESS);
                }
                Err(e) => {
                    writeln!(out, "error on line {}: {}", e.line, e.message)?;
                    if !e.line_str.is_empty() {
                        writeln!(out, "    {}", e.line_str)?;
                    }
                    return Ok(ExitCode::FAILURE);
                }
            }
        }
        Command::Validate { dir } => {
            let problems = Card::from_dir(dir)?.validate();
            for p in &problems {
                writeln!(out, "{:?}: {p}", p.severity())?;
            }
            let errors = problems
                .iter()
                .filter(|p| p.severity() == Severity::Error)
                .count();
            writeln!(out, "{} problem(s), {errors} error(s)", problems.len())?;
            return Ok(if errors > 0 {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            });
        }
        _ => {}
    }

    let poll_interval = timing.poll_interval;
    let handle = DeviceHandle::spawn(connector, timing);
    match cli.command {
        Command::Info => {
            let info = handle.run(|s| s.refresh_info().cloned())?;
            writeln!(out, "duckyPad (2020)")?;
            writeln!(out, "  serial:    {}", info.serial())?;
            writeln!(out, "  firmware:  {}", info.firmware)?;
            writeln!(out, "  profile:   {}", info.current_profile)?;
            writeln!(
                out,
                "  sleeping:  {}",
                if info.is_sleeping { "yes" } else { "no" }
            )?;
            let clock = if info.is_rtc_valid {
                chrono::DateTime::from_timestamp(i64::from(info.unix_time), 0)
                    .map(|t| t.to_rfc3339())
                    .unwrap_or_else(|| info.unix_time.to_string())
            } else {
                "not set".into()
            };
            writeln!(
                out,
                "  clock:     {clock} (UTC offset {} min)",
                info.utc_offset_minutes
            )?;
            if !dp_device::SUPPORTED_FIRMWARE.contains(&info.firmware) {
                writeln!(
                    out,
                    "  note:      firmware outside 3.0.0 to 3.10.0; read-only"
                )?;
            }
        }
        Command::Goto { profile } => {
            match profile.parse::<u8>() {
                Ok(n) => handle.run(move |s| s.goto_profile_number(n))?,
                Err(_) => {
                    let name = ProfileName::new(profile)?;
                    handle.run(move |s| s.goto_profile_name(&name))?;
                }
            }
            writeln!(out, "ok")?;
        }
        Command::Next => {
            handle.run(|s| s.next_profile())?;
            writeln!(out, "ok")?;
        }
        Command::Prev => {
            handle.run(|s| s.prev_profile())?;
            writeln!(out, "ok")?;
        }
        Command::Dump { out: dir } => {
            let store = store(cli.backups)?;
            let (serial, firmware) = handle.run(|s| {
                let i = s.refresh_info()?;
                Ok((i.serial(), s.info().firmware.to_string()))
            })?;
            writeln!(
                out,
                "Reading duckyPad {serial} (firmware {firmware}). Keys pause until it restarts."
            )?;
            let r = dp_sync::read_card(&handle, &store, "dump", |_| {})?;
            writeln!(
                out,
                "{} files ({} read individually). Backup: {}",
                r.card.files().len(),
                r.fetched,
                r.backup.display()
            )?;
            if let Some(dir) = dir {
                r.card.write_dir(&dir)?;
                writeln!(out, "Written to {}", dir.display())?;
            }
        }
        Command::Push {
            dir,
            yes,
            allow_folder_delete,
            no_compile,
        } => {
            let store = store(cli.backups)?;
            let mut target = Card::from_dir(&dir)?;
            if !no_compile && let Err(problems) = dp_sync::compile_card(&mut target) {
                for p in &problems {
                    writeln!(out, "error: {p}")?;
                }
                return Err("scripts do not compile; nothing was written".into());
            }
            let errors: Vec<String> = target
                .validate()
                .into_iter()
                .filter(|p| p.severity() == Severity::Error)
                .map(|p| p.to_string())
                .collect();
            if !errors.is_empty() {
                for e in &errors {
                    writeln!(out, "error: {e}")?;
                }
                return Err("the card folder has errors; nothing was written".into());
            }
            let mut confirm = |plan: &Plan| -> bool {
                let _ = print_plan(out, plan);
                if plan.deletes_folders() && !allow_folder_delete {
                    let _ = writeln!(
                        out,
                        "This plan deletes whole profile folders. Re-run with --allow-folder-delete to allow it."
                    );
                    return false;
                }
                if yes {
                    return true;
                }
                let _ = write!(
                    out,
                    "Write these changes to the duckyPad? A backup was taken first. [y/N] "
                );
                let _ = out.flush();
                let mut line = String::new();
                input.read_line(&mut line).is_ok() && line.trim().eq_ignore_ascii_case("y")
            };
            let mut progress = |p: SaveProgress| {
                if let SaveProgress::BackedUp { dir } = &p {
                    tracing::info!("backup {}", dir.display());
                }
            };
            match dp_sync::save(&handle, &store, &target, &mut confirm, &mut progress) {
                Ok(SaveOutcome::NothingToDo { backup }) => {
                    writeln!(
                        out,
                        "The duckyPad already matches. Backup: {}",
                        backup.display()
                    )?;
                }
                Ok(SaveOutcome::Cancelled { backup }) => {
                    writeln!(
                        out,
                        "Cancelled; nothing was written. Backup: {}",
                        backup.display()
                    )?;
                    return Ok(ExitCode::from(2));
                }
                Ok(SaveOutcome::Saved { backup, ops }) => {
                    writeln!(
                        out,
                        "Saved and verified ({ops} steps). Backup: {}",
                        backup.display()
                    )?;
                }
                Err(SyncError::Device(e)) if e.is_disconnect() => {
                    writeln!(
                        out,
                        "The duckyPad was disconnected during the save. Plug it back in and run `dp-cli resume`."
                    )?;
                    return Err(e.into());
                }
                Err(e) => return Err(e.into()),
            }
        }
        Command::Backups { serial } => {
            let store = store(cli.backups)?;
            let serial = match serial {
                Some(s) => s,
                None => handle.run(|s| Ok(s.serial()))?,
            };
            for b in store.list(&serial)? {
                let status = b
                    .journal()?
                    .map(|j| format!(" save {:?} {}/{}", j.status, j.done, j.ops.len()))
                    .unwrap_or_default();
                writeln!(
                    out,
                    "{}  {:<13} {:>3} files{}  {}",
                    b.manifest.created,
                    b.manifest.reason,
                    b.manifest.files.len(),
                    status,
                    b.dir.display()
                )?;
            }
        }
        Command::Dfu {
            command:
                DfuCommand::Flash {
                    file,
                    no_backup,
                    wait,
                },
        } => {
            return dfu_flash(
                &handle,
                cli.backups,
                dfu,
                &file,
                no_backup,
                std::time::Duration::from_secs(wait),
                poll_interval,
                out,
                input,
            );
        }
        Command::Resume => {
            let store = store(cli.backups)?;
            let serial = handle.run(|s| Ok(s.serial()))?;
            let Some((backup, journal)) = store.unfinished_save(&serial)? else {
                writeln!(out, "No unfinished save for {serial}.")?;
                return Ok(ExitCode::SUCCESS);
            };
            writeln!(
                out,
                "Resuming the save from {} at step {} of {}.",
                backup.dir.display(),
                journal.done + 1,
                journal.ops.len()
            )?;
            dp_sync::resume(&handle, &backup, journal, &mut |_| {})?;
            writeln!(out, "Saved and verified.")?;
        }
        Command::Diff { .. }
        | Command::Validate { .. }
        | Command::Compile { .. }
        | Command::Dfu { .. } => {}
    }
    Ok(ExitCode::SUCCESS)
}

/// `dp-cli dfu flash`: check the file, back up the card, wait for DFU mode,
/// confirm by typing the version, flash, then check the version the duckyPad
/// reports after restarting (DPS-132, DPS-133).
#[allow(clippy::too_many_arguments)]
fn dfu_flash(
    handle: &DeviceHandle,
    backups: Option<PathBuf>,
    dfu: &dyn DfuBackend,
    file: &std::path::Path,
    no_backup: bool,
    wait: std::time::Duration,
    poll_interval: std::time::Duration,
    out: &mut dyn Write,
    input: &mut dyn BufRead,
) -> Res<ExitCode> {
    // Half the HID poll interval: 500 ms normally.
    let poll = poll_interval / 2;
    let bytes = std::fs::read(file)?;
    let img = dp_dfu::FirmwareImage::from_file(
        &file.to_string_lossy(),
        &bytes,
        &dp_device::SUPPORTED_FIRMWARE,
    )?;
    writeln!(
        out,
        "{}: firmware {} ({})",
        img.name,
        img.version,
        img.summary()
    )?;

    // Back up the card while the duckyPad is still a keyboard.
    let on_hid = handle.run(|s| s.refresh_info().cloned());
    let serial = match on_hid {
        Ok(info) => {
            writeln!(
                out,
                "duckyPad {} runs firmware {}. Backing up its card…",
                info.serial(),
                info.firmware
            )?;
            let r = dp_sync::read_card(handle, &store(backups)?, "before-firmware", |_| {})?;
            writeln!(out, "Backup: {}", r.backup.display())?;
            Some(info.serial())
        }
        Err(_) if no_backup => {
            writeln!(
                out,
                "No duckyPad on USB as a keyboard; flashing without a card backup (--no-backup)."
            )?;
            None
        }
        Err(_) => {
            return Err("The duckyPad is not connected normally, so its card cannot be backed up first. Connect it normally and run this again, or pass --no-backup if it is already in DFU mode.".into());
        }
    };

    writeln!(
        out,
        "Put the duckyPad in DFU mode: unplug it, hold the DFU button, plug it back in, then release the button. Waiting for the bootloader (USB 0483:DF11)…"
    )?;
    let start = std::time::Instant::now();
    let location = loop {
        let found = dfu.scan()?;
        match found.len() {
            1 => break found.into_iter().next().unwrap_or_default(),
            0 => {}
            n => {
                return Err(format!(
                    "{n} devices in DFU mode are connected. Unplug all but the duckyPad."
                )
                .into());
            }
        }
        if start.elapsed() >= wait {
            return Err("No duckyPad in DFU mode appeared. Nothing was written.".into());
        }
        std::thread::sleep(poll);
    };

    write!(
        out,
        "Flash firmware {} ({}) to the bootloader at {location}? Type {} to continue: ",
        img.version,
        img.summary(),
        img.version
    )?;
    out.flush()?;
    let mut line = String::new();
    input.read_line(&mut line)?;
    if line.trim() != img.version.to_string() {
        writeln!(out, "Cancelled. Nothing was written.")?;
        return Ok(ExitCode::from(2));
    }

    let transport = dfu.open()?;
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let mut last = 0usize;
    let mut lines = Vec::new();
    let result = dp_dfu::flash(&transport, &img, &cancel, &mut |p| match p {
        dp_dfu::Progress::Erasing { done, total } if done == total => {
            lines.push(format!("Erased {total} pages."));
        }
        dp_dfu::Progress::Writing { done, total } => {
            let pct = done * 100 / total.max(1);
            if pct >= last + 25 || done == total {
                last = pct;
                lines.push(format!("Written {pct}%"));
            }
        }
        _ => {}
    });
    drop(transport);
    for l in lines {
        writeln!(out, "{l}")?;
    }
    match result {
        Ok(dp_dfu::Outcome::Left) => writeln!(out, "Flashed. The duckyPad is restarting.")?,
        Ok(dp_dfu::Outcome::StayedInBootloader) => writeln!(
            out,
            "Flashed. Press RESET on the board, or unplug the duckyPad and plug it back in."
        )?,
        Err(e) => {
            writeln!(out, "Flash failed: {e}")?;
            return Ok(ExitCode::FAILURE);
        }
    }

    // Wait for the duckyPad to come back and report its version.
    let Some(serial) = serial else {
        return Ok(ExitCode::SUCCESS);
    };
    let start = std::time::Instant::now();
    loop {
        let seen = handle.run(|s| s.refresh_info().cloned()).ok();
        match dp_dfu::post::verify(img.version, &serial, seen.as_ref()) {
            dp_dfu::post::PostCheck::Ok => {
                writeln!(out, "duckyPad {serial} runs firmware {}.", img.version)?;
                return Ok(ExitCode::SUCCESS);
            }
            dp_dfu::post::PostCheck::WrongVersion(v) => {
                writeln!(
                    out,
                    "The duckyPad reports firmware {v}, not {}. Flash it again.",
                    img.version
                )?;
                return Ok(ExitCode::FAILURE);
            }
            dp_dfu::post::PostCheck::Pending | dp_dfu::post::PostCheck::OtherDevice(_) => {}
        }
        if start.elapsed() >= dp_dfu::post::RECONNECT_WAIT {
            writeln!(
                out,
                "The duckyPad has not reconnected. Press RESET on the board, or unplug it and plug it back in, then run dp-cli info."
            )?;
            return Ok(ExitCode::FAILURE);
        }
        std::thread::sleep(poll);
    }
}

fn print_plan(out: &mut dyn Write, plan: &Plan) -> std::io::Result<()> {
    if plan.is_empty() {
        return writeln!(out, "No changes.");
    }
    for op in &plan.ops {
        let line = match op {
            dp_sync::Op::MkDir { path } => format!("  create folder  {path}"),
            dp_sync::Op::Write { path, len, .. } => {
                format!("  write          {path} ({len} bytes)")
            }
            dp_sync::Op::Delete { path } => format!("  delete         {path}"),
            dp_sync::Op::RmDir { path } => {
                format!("  DELETE FOLDER  {path} (and everything in it)")
            }
        };
        writeln!(out, "{line}")?;
    }
    writeln!(
        out,
        "{} step(s), {} bytes to write",
        plan.ops.len(),
        plan.bytes_to_write()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use dp_device::FakeConnector;
    use dp_proto::fake::FakeDuckyPad;

    fn device() -> FakeDuckyPad {
        FakeDuckyPad::with_files([
            ("/profile_info.txt", &b"1 A\n2 B\n"[..]),
            ("/profile_A/config.txt", b"z1 X\n"),
            ("/profile_B/config.txt", b""),
        ])
    }

    fn cli(args: &[&str]) -> Cli {
        Cli::parse_from(std::iter::once("dp-cli").chain(args.iter().copied()))
    }

    /// Simulated bootloaders: `count` of them on USB, all backed by `sim`.
    struct SimDfu {
        sim: dp_dfu::sim::SimBootloader,
        count: usize,
    }

    impl DfuBackend for SimDfu {
        fn scan(&self) -> Result<Vec<String>, String> {
            Ok((0..self.count).map(|i| format!("sim-{i}")).collect())
        }
        fn open(&self) -> Result<Box<dyn dp_dfu::transport::Transport + '_>, String> {
            Ok(Box::new(&self.sim))
        }
    }

    fn no_dfu() -> SimDfu {
        SimDfu {
            sim: dp_dfu::sim::SimBootloader::new(),
            count: 0,
        }
    }

    fn exec(d: &FakeDuckyPad, args: &[&str], input: &str) -> (Res<ExitCode>, String) {
        exec_dfu(d, &no_dfu(), args, input)
    }

    fn exec_dfu(
        d: &FakeDuckyPad,
        dfu: &SimDfu,
        args: &[&str],
        input: &str,
    ) -> (Res<ExitCode>, String) {
        let mut out = Vec::new();
        let mut inp = std::io::Cursor::new(input.as_bytes().to_vec());
        let r = run(
            cli(args),
            Box::new(FakeConnector::new(d.clone())),
            Timing::fast(),
            dfu,
            &mut out,
            &mut inp,
        );
        (r, String::from_utf8(out).unwrap())
    }

    const FIRMWARE: &[u8] = include_bytes!("../../dp-dfu/tests/fixtures/duckypad_v3.0.4.dfu");

    /// The real 3.0.4 file in a temp folder, and a backups folder.
    fn firmware_file() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let f = tmp.path().join("duckypad_v3.0.4.dfu");
        std::fs::write(&f, FIRMWARE).unwrap();
        let b = tmp.path().join("backups");
        (tmp, f, b)
    }

    fn payload() -> Vec<u8> {
        dp_dfu::FirmwareImage::from_file(
            "duckypad_v3.0.4.dfu",
            FIRMWARE,
            &dp_device::SUPPORTED_FIRMWARE,
        )
        .unwrap()
        .payload
    }

    #[test]
    fn dfu_inspect() {
        let (_t, f, _) = firmware_file();
        let d = device();
        d.unplug();
        let (r, out) = exec(&d, &["dfu", "inspect", f.to_str().unwrap()], "");
        assert_eq!(r.unwrap(), ExitCode::SUCCESS);
        assert!(out.contains("firmware 3.0.4"), "{out}");
        assert!(out.contains("62,797 bytes, DfuSe, CRC OK"), "{out}");
        assert!(
            out.contains("62488 bytes at 0x08000000, CRC 0xD5A5C9F0"),
            "{out}"
        );

        let mut bad = FIRMWARE.to_vec();
        bad[3000] ^= 1;
        std::fs::write(&f, bad).unwrap();
        let (r, out) = exec(&d, &["dfu", "inspect", f.to_str().unwrap()], "");
        assert_eq!(r.unwrap(), ExitCode::FAILURE);
        assert!(out.contains("Not flashable: The file is damaged"), "{out}");
    }

    #[test]
    fn dfu_devices() {
        let d = device();
        let (r, out) = exec(&d, &["dfu", "devices"], "");
        assert_eq!(r.unwrap(), ExitCode::SUCCESS);
        assert!(out.contains("No device in DFU mode"), "{out}");
        let one = SimDfu {
            count: 1,
            ..no_dfu()
        };
        let (_, out) = exec_dfu(&d, &one, &["dfu", "devices"], "");
        assert!(out.contains("STM32 bootloader at sim-0"), "{out}");
    }

    #[test]
    fn dfu_flash_backs_up_confirms_flashes_and_checks_version() {
        let (_t, f, b) = firmware_file();
        let d = device();
        let dfu = SimDfu {
            count: 1,
            ..no_dfu()
        };
        let (r, out) = exec_dfu(
            &d,
            &dfu,
            &[
                "--backups",
                b.to_str().unwrap(),
                "dfu",
                "flash",
                f.to_str().unwrap(),
            ],
            "3.0.4\n",
        );
        assert_eq!(r.unwrap(), ExitCode::SUCCESS, "{out}");
        assert!(out.contains("Backup: "), "{out}");
        assert!(out.contains("Type 3.0.4 to continue"), "{out}");
        assert!(out.contains("Written 100%"), "{out}");
        assert!(
            out.contains("Flashed. The duckyPad is restarting."),
            "{out}"
        );
        assert!(out.contains("runs firmware 3.0.4"), "{out}");
        let p = payload();
        assert_eq!(dfu.sim.flash(0x0800_0000, p.len()), p);
        // The backup is labelled for the firmware update.
        let reasons: Vec<String> = BackupStore::new(&b)
            .list("78426107")
            .unwrap()
            .into_iter()
            .map(|b| b.manifest.reason)
            .collect();
        assert_eq!(reasons, vec!["before-firmware"]);
    }

    #[test]
    fn dfu_flash_wrong_answer_cancels() {
        let (_t, f, b) = firmware_file();
        let d = device();
        let dfu = SimDfu {
            count: 1,
            ..no_dfu()
        };
        for answer in ["y\n", "3.0.5\n", "\n", ""] {
            let (r, out) = exec_dfu(
                &d,
                &dfu,
                &[
                    "--backups",
                    b.to_str().unwrap(),
                    "dfu",
                    "flash",
                    f.to_str().unwrap(),
                ],
                answer,
            );
            assert_eq!(r.unwrap(), ExitCode::from(2), "{answer:?}: {out}");
            assert!(out.contains("Cancelled. Nothing was written."), "{out}");
        }
        assert!(
            dfu.sim.requests().is_empty(),
            "nothing sent to the bootloader"
        );
    }

    #[test]
    fn dfu_flash_needs_a_backup_or_no_backup() {
        let (_t, f, b) = firmware_file();
        let d = device();
        d.unplug();
        let dfu = SimDfu {
            count: 1,
            ..no_dfu()
        };
        let args = [
            "--backups",
            b.to_str().unwrap(),
            "dfu",
            "flash",
            f.to_str().unwrap(),
        ];
        let (r, _) = exec_dfu(&d, &dfu, &args, "3.0.4\n");
        assert!(r.unwrap_err().to_string().contains("cannot be backed up"));
        assert!(dfu.sim.requests().is_empty());
        let mut with = args.to_vec();
        with.push("--no-backup");
        let (r, out) = exec_dfu(&d, &dfu, &with, "3.0.4\n");
        assert_eq!(r.unwrap(), ExitCode::SUCCESS, "{out}");
        assert!(out.contains("without a card backup"), "{out}");
        assert!(dfu.sim.left());
    }

    #[test]
    fn dfu_flash_refuses_two_bootloaders_and_bad_files() {
        let (_t, f, b) = firmware_file();
        let d = device();
        let two = SimDfu {
            count: 2,
            ..no_dfu()
        };
        let (r, _) = exec_dfu(
            &d,
            &two,
            &[
                "--backups",
                b.to_str().unwrap(),
                "dfu",
                "flash",
                f.to_str().unwrap(),
            ],
            "3.0.4\n",
        );
        assert!(r.unwrap_err().to_string().contains("2 devices in DFU mode"));
        assert!(two.sim.requests().is_empty());

        let wrong = f.with_file_name("duckypad_v9.0.0.dfu");
        std::fs::write(&wrong, FIRMWARE).unwrap();
        let one = SimDfu {
            count: 1,
            ..no_dfu()
        };
        let (r, _) = exec_dfu(
            &d,
            &one,
            &["dfu", "flash", wrong.to_str().unwrap()],
            "9.0.0\n",
        );
        assert!(r.unwrap_err().to_string().contains("outside the range"));
        assert!(one.sim.requests().is_empty());
    }

    #[test]
    fn dfu_flash_failure_is_reported() {
        let (_t, f, b) = firmware_file();
        let d = device();
        let dfu = SimDfu {
            sim: dp_dfu::sim::SimBootloader::new().with_faults(dp_dfu::sim::Faults {
                disconnect_after_blocks: Some(3),
                ..Default::default()
            }),
            count: 1,
        };
        let (r, out) = exec_dfu(
            &d,
            &dfu,
            &[
                "--backups",
                b.to_str().unwrap(),
                "dfu",
                "flash",
                f.to_str().unwrap(),
            ],
            "3.0.4\n",
        );
        assert_eq!(r.unwrap(), ExitCode::FAILURE);
        assert!(
            out.contains("Flash failed: The duckyPad disconnected after 6144 bytes"),
            "{out}"
        );
    }

    #[test]
    fn info_and_goto() {
        let d = device();
        let (r, out) = exec(&d, &["info"], "");
        assert_eq!(r.unwrap(), ExitCode::SUCCESS);
        assert!(out.contains("serial:    78426107"), "{out}");
        assert!(out.contains("firmware:  3.0.4"));
        assert_eq!(exec(&d, &["goto", "B"], "").0.unwrap(), ExitCode::SUCCESS);
        assert_eq!(d.state().current_profile, 2);
        assert_eq!(exec(&d, &["goto", "1"], "").0.unwrap(), ExitCode::SUCCESS);
        assert_eq!(d.state().current_profile, 1);
    }

    #[test]
    fn dump_then_push_with_confirmation() {
        let d = device();
        let tmp = tempfile::tempdir().unwrap();
        let backups = tmp.path().join("b");
        let card_dir = tmp.path().join("card");
        let b = backups.to_str().unwrap();
        let c = card_dir.to_str().unwrap();
        let (r, out) = exec(&d, &["--backups", b, "dump", "--out", c], "");
        assert_eq!(r.unwrap(), ExitCode::SUCCESS);
        assert!(out.contains("Backup:"), "{out}");
        assert!(!d.state().file_access_mode, "device restarted after dump");

        std::fs::write(card_dir.join("profile_A/config.txt"), "z1 Y\n").unwrap();
        // Answer "n": nothing written.
        let (r, out) = exec(&d, &["--backups", b, "push", c], "n\n");
        assert_eq!(r.unwrap(), ExitCode::from(2));
        assert!(
            out.contains("write          /profile_A/config.txt"),
            "{out}"
        );
        assert_eq!(d.state().files["/profile_A/config.txt"], b"z1 X\n");
        // Answer "y".
        let (r, out) = exec(&d, &["--backups", b, "push", c], "y\n");
        assert_eq!(r.unwrap(), ExitCode::SUCCESS);
        assert!(out.contains("Saved and verified"), "{out}");
        assert_eq!(d.state().files["/profile_A/config.txt"], b"z1 Y\n");
        let (_, out) = exec(&d, &["--backups", b, "backups"], "");
        assert_eq!(out.lines().count(), 3, "dump, cancelled push, push: {out}");
    }

    #[test]
    fn folder_delete_needs_explicit_flag() {
        let d = device();
        let tmp = tempfile::tempdir().unwrap();
        let b = tmp.path().join("b");
        let c = tmp.path().join("card");
        assert_eq!(
            exec(
                &d,
                &[
                    "--backups",
                    b.to_str().unwrap(),
                    "dump",
                    "--out",
                    c.to_str().unwrap(),
                ],
                "",
            )
            .0
            .unwrap(),
            ExitCode::SUCCESS
        );
        std::fs::remove_dir_all(c.join("profile_B")).unwrap();
        std::fs::write(c.join("profile_info.txt"), "1 A\n").unwrap();
        let (r, out) = exec(
            &d,
            &[
                "--backups",
                b.to_str().unwrap(),
                "push",
                "--yes",
                c.to_str().unwrap(),
            ],
            "",
        );
        assert_eq!(r.unwrap(), ExitCode::from(2));
        assert!(out.contains("--allow-folder-delete"), "{out}");
        assert!(d.state().files.contains_key("/profile_B/config.txt"));
    }

    #[test]
    fn validate_offline() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("profile_info.txt"), "1 A\n").unwrap();
        std::fs::create_dir(tmp.path().join("profile_A")).unwrap();
        std::fs::write(tmp.path().join("profile_A/config.txt"), "z1 Photoshop\n").unwrap();
        let d = device();
        d.unplug();
        let (r, out) = exec(&d, &["validate", tmp.path().to_str().unwrap()], "");
        assert_eq!(r.unwrap(), ExitCode::SUCCESS);
        assert!(out.contains("Photosh"), "{out}");
    }

    #[test]
    fn compile_offline() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("k.txt");
        let dst = tmp.path().join("k.dsb");
        std::fs::write(&src, "STRING hello\n").unwrap();
        let d = device();
        let (r, out) = exec(
            &d,
            &[
                "compile",
                src.to_str().unwrap(),
                "--out",
                dst.to_str().unwrap(),
            ],
            "",
        );
        assert_eq!(r.unwrap(), ExitCode::SUCCESS);
        assert!(out.contains("bytes"), "{out}");
        assert_eq!(
            std::fs::read(&dst).unwrap(),
            dp_script::compile("STRING hello\n").unwrap()
        );
        std::fs::write(&src, "IF 1\n").unwrap();
        let (r, out) = exec(&d, &["compile", src.to_str().unwrap()], "");
        assert_eq!(r.unwrap(), ExitCode::FAILURE);
        assert!(out.contains("Missing END_IF"), "{out}");
    }

    #[test]
    fn push_recompiles_scripts() {
        let d = device();
        let tmp = tempfile::tempdir().unwrap();
        let b = tmp.path().join("b");
        let c = tmp.path().join("card");
        assert_eq!(
            exec(
                &d,
                &[
                    "--backups",
                    b.to_str().unwrap(),
                    "dump",
                    "--out",
                    c.to_str().unwrap(),
                ],
                "",
            )
            .0
            .unwrap(),
            ExitCode::SUCCESS
        );
        std::fs::write(c.join("profile_A/key2.txt"), "STRING new\n").unwrap();
        let (r, out) = exec(
            &d,
            &[
                "--backups",
                b.to_str().unwrap(),
                "push",
                "--yes",
                c.to_str().unwrap(),
            ],
            "",
        );
        assert_eq!(r.unwrap(), ExitCode::SUCCESS);
        assert!(out.contains("/profile_A/key2.dsb"), "{out}");
        assert_eq!(
            d.state().files["/profile_A/key2.dsb"],
            dp_script::compile_key(
                "STRING new\n",
                dp_script::KeyFlags::default(),
                Some(&dp_script::ImportSources::configurator(None))
            )
            .unwrap()
        );
    }

    #[test]
    fn no_device() {
        let d = device();
        d.unplug();
        let (r, _) = exec(&d, &["info"], "");
        assert!(r.unwrap_err().to_string().contains("no duckyPad"));
    }
}
