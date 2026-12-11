//! `dp-cli`: duckyPad (2020) from the terminal (E6).

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use dp_device::{Connector, DeviceHandle, Timing};
use dp_model::{Card, ProfileName, Severity};
use dp_sync::{BackupStore, DumpProgress, Plan, SaveOutcome, SaveProgress, SyncError};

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
    match run(cli, connector(), Timing::default(), &mut out, &mut input) {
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
    out: &mut dyn Write,
    input: &mut dyn BufRead,
) -> Res<ExitCode> {
    // Offline commands first: they never open the device.
    match &cli.command {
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
            let lease = handle.lease()?;
            let serial = lease.run(|s| s.refresh_info().map(|i| i.serial()))?;
            let firmware = lease.run(|s| Ok(s.info().firmware.to_string()))?;
            let cache = store.md5_cache(&serial)?;
            writeln!(
                out,
                "Reading duckyPad {serial} (firmware {firmware}). Keys pause until it restarts."
            )?;
            let (card, fetched) = lease.run(move |s| {
                let mut fetched = 0usize;
                let card = dp_sync::dump_card(s, &cache, &mut |p| {
                    if matches!(p, DumpProgress::Fetching { .. }) {
                        fetched += 1;
                    }
                })
                .map_err(|e| dp_device::DeviceError::Protocol(e.to_string()))?;
                Ok((card, fetched))
            })?;
            writeln!(out, "Restarting the duckyPad...")?;
            lease.finish()?;
            let backup = store.create(&serial, &firmware, "dump", &card)?;
            writeln!(
                out,
                "{} files ({} read individually). Backup: {}",
                card.files().len(),
                fetched,
                backup.dir.display()
            )?;
            if let Some(dir) = dir {
                card.write_dir(&dir)?;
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
        Command::Diff { .. } | Command::Validate { .. } | Command::Compile { .. } => {}
    }
    Ok(ExitCode::SUCCESS)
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

    fn exec(d: &FakeDuckyPad, args: &[&str], input: &str) -> (Res<ExitCode>, String) {
        let mut out = Vec::new();
        let mut inp = std::io::Cursor::new(input.as_bytes().to_vec());
        let r = run(
            cli(args),
            Box::new(FakeConnector::new(d.clone())),
            Timing::fast(),
            &mut out,
            &mut inp,
        );
        (r, String::from_utf8(out).unwrap())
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
