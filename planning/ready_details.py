"""Ready-level details for stories that started as Draft (E2, E4, E5, E6).
Merged into planning/stories.py by tools/gen_stories.py. Filled on 12 Dec 2026
during the build rather than before it; the PRs say so."""

D = "crates/dp-device/src/"
S = "crates/dp-script/src/"
Y = "crates/dp-sync/src/"
C = "crates/dp-cli/src/main.rs"

READY = {
    # E2
    "DPS-020": dict(path=D + "actor.rs", fr=["One thread owns the session; requests run in order.", "The thread stops when the last handle drops, resetting the device out of File Access Mode first."],
                    api="`DeviceHandle::spawn(Box<dyn Connector>, Timing)`, `run(FnOnce(&mut Session))`, `subscribe()`, `state()`",
                    ac=["**Given** 4 threads calling `next_profile` **when** run together **then** all succeed and the state stays Ready."],
                    tests=[("AC-1", "actor::tests::connects_and_serialises_requests", "unit")]),
    "DPS-021": dict(path=D + "actor.rs", fr=["Poll every second; unplug → Disconnected; plug in → Ready."],
                    events="`DeviceEvent::StateChanged(ConnectionState)` with `Disconnected`, `Ready{info, read_only}`, `FileAccess{info}`, `Resetting`, `Error(String)`",
                    ac=["**Given** a connected fake **when** it is unplugged then plugged in **then** events Disconnected then Ready arrive within 2 s."],
                    tests=[("AC-1", "actor::tests::hot_plug_events", "unit")]),
    "DPS-022": dict(path=D + "session.rs", fr=["Backoff 100 ms doubling to 2 s, 30 s total.", "Only for replies whose byte 2 is a status (not read-file, open-for-read, SD dump)."],
                    ac=["**Given** BUSY 3 times **when** next_profile **then** it succeeds.", "**Given** permanent BUSY **when** next_profile **then** `DeviceError::Busy` and only that request was retried."],
                    tests=[("AC-1", "session::tests::busy_backoff_then_ok", "unit"), ("AC-2", "session::tests::busy_too_long_gives_up_without_forcing", "unit")]),
    "DPS-023": dict(path=D + "session.rs", hardware=True, fr=["Send reset, read the reply if any, wait 5 s, reconnect matching the serial for 15 s."],
                    ac=["**Given** Nilesh's duckyPad after a dump **when** reset **then** it reconnects as 16604A78 (hardware run 12 Dec 2026: passed)."],
                    tests=[("AC-1", "session::tests::write_file_in_60_byte_chunks_and_reset + dp-cli dump on hardware", "unit + hardware")]),
    "DPS-024": dict(path=D + "actor.rs", fr=["`lease()` blocks other `run` calls with `DeviceError::Leased`; dropping the lease resets if File Access Mode was entered."],
                    ac=["**Given** a lease **when** another caller runs a command **then** `Leased`; **when** the lease drops **then** the device is reset once."],
                    tests=[("AC-1", "actor::tests::lease_blocks_others_and_resets_on_drop", "unit")]),
    "DPS-025": dict(path=D + "config.rs, session.rs", fr=["Firmware outside 3.0.0..=3.10.0 is read-only; refresh_info recomputes it."],
                    ac=["**Given** firmware 2.4.0 **when** writing **then** `DeviceError::ReadOnly`; reading still works."],
                    tests=[("AC-1", "session::tests::unsupported_firmware_is_read_only", "unit")]),
    # E4
    "DPS-040": dict(path="planning/tools/gen_dsvm_tables.py, " + S + "tables.rs", fr=["Tables are generated from the vendored reference.", "CI checks they are current and match firmware 3.0.4 opcode codes and lengths."],
                    ac=["**Given** the vendored reference and firmware **when** `gen_dsvm_tables.py --check` runs **then** it passes (83 opcodes match)."],
                    tests=[("AC-1", "CI step: gen_dsvm_tables.py --check", "CI")]),
    "DPS-041": dict(path=S + "preprocess.rs", fr=["Port of dsvm_preprocessor.py including DEFINE ordering, REPEAT object sharing and LOOP expansion."],
                    ac=["**Given** the corpus **when** compiled **then** output is byte-identical (see DPS-049)."], tests=[("AC-1", "preprocess::tests::*, tests/differential.rs", "unit + integration")]),
    "DPS-042": dict(path=S + "ds2py.rs, " + S + "pyparse.rs", fr=["Rewrite lines to Python text exactly; parse the joined source like ast.parse."],
                    ac=["**Given** `DELAY $a + 1` **when** compiled **then** it fails like the reference."], tests=[("AC-1", "tests/fixtures/stress.json hand/bad_delay_spaces", "integration")]),
    "DPS-043": dict(path=S + "pyparse.rs", fr=["Python precedence and associativity; chained comparisons parsed then rejected."],
                    ac=["**Given** `not a == b` **then** Not(Compare)", "**Given** `-a ** b ** c` **then** USub(Pow(a, Pow(b, c)))"], tests=[("AC-1, AC-2", "pyparse::tests::python_precedence", "unit")]),
    "DPS-044": dict(path=S + "codegen.rs", fr=["Reserved, argument, local and global classification as the reference; globals sorted from 0xF000."],
                    ac=["**Given** a function with args and locals **then** bytes match the reference."], tests=[("AC-1", "stress hand/functions, hand/string_local_vars", "integration")]),
    "DPS-045": dict(path=S + "optimize.rs, " + S + "assemble.rs", fr=["Folding with Python big-int semantics; dead function removal; peephole pass."],
                    ac=["**Given** `(0 - 7) / 2` **then** folds to -3", "**Given** `5 % 3` **then** fails like the reference (DEC-008)"], tests=[("AC-1, AC-2", "optimize::tests::*", "unit")]),
    "DPS-046": dict(path=S + "codegen.rs, " + S + "assemble.rs", fr=["Labels, strings with $var markers, layout and encoding as compile_to_bin."],
                    ac=["**Given** 1,251 differential cases and Nilesh's 85 scripts **then** all byte-identical."], tests=[("AC-1", "tests/differential.rs (+ hardware-data run)", "integration")]),
    "DPS-047": dict(path=S + "lib.rs", fr=["Errors carry the original script line and text."],
                    ac=["**Given** `IF 1` without END_IF on line 2 **then** the error is on line 2."], tests=[("AC-1", "compile::tests::errors_leave_card_unchanged (dp-sync)", "unit")]),
    "DPS-048": dict(path=S + "lib.rs", fr=["Standard library pinned via include_str! from the vendored commit; USE_UH from /user_header.txt."],
                    ac=["**Given** USE_STDLIB and USE_UH cases **then** byte-identical to the reference with the same imports."], tests=[("AC-1", "stress imports/*", "integration")]),
    "DPS-049": dict(path="crates/dp-script/tests/differential.rs, planning/tools/gen_*.py", fr=["Fixtures generated by the reference; 1,000 generated expressions plus hand-written quirk cases."],
                    ac=["**Given** the committed fixtures **when** `cargo test` **then** every case matches bytes or fails like the reference."], tests=[("AC-1", "differential::vendored_corpus_is_byte_identical, stress_corpus_is_byte_identical", "integration")]),
    "DPS-050": dict(path=S + "lint.rs", fr=["Secret-looking STRING lines warn; long fast STRING lines hint; 2020 size and variable limits are errors."],
                    ac=["**Given** `// my password` then `STRING hunter2` **then** a warning on line 2", "**Given** 65 globals **then** a 2020 limit error"], tests=[("AC-1, AC-2", "lint::tests::*", "unit")]),
    # E5
    "DPS-060": dict(path=Y + "dump.rs", hardware=True, fr=["MD5 files reused from the 5 newest backups."], ac=["**Given** an unchanged card **when** dumped twice **then** the second dump reads 5 files instead of 18 (hardware 12 Dec 2026)."], tests=[("AC-1", "dump::tests::cache_avoids_reading_md5_files + hardware", "unit + hardware")]),
    "DPS-061": dict(path=Y + "dump.rs", fr=["Also read profile_info, user_header, dpp_config, gv.sps and the active keymap."], ac=["**Given** a card with dpp_config naming German **then** the German keymap is in the dump."], tests=[("AC-1", "dump::tests::dump_fetches_md5_files_and_root_files", "unit")]),
    "DPS-062": dict(path=Y + "backup.rs", files="`<root>/<serial>/<timestamp>/{manifest.json, card/, target/, journal.json}`", fr=["Every save creates a full backup first."], ac=["**Given** two dumps in one second **then** two distinct backup folders."], tests=[("AC-1", "backup::tests::create_list_and_cache", "unit")]),
    "DPS-063": dict(path=Y + "plan.rs", fr=["Only managed files; profile_info.txt last; touched profiles drop state_dpp.sps; folder deletes flagged."], ac=["**Given** one key name change **then** the plan writes config.txt and deletes that profile's state only."], tests=[("AC-1", "plan::tests::one_key_name_change_writes_one_file", "unit")]),
    "DPS-064": dict(path=Y + "save.rs", fr=["Journal written atomically after every step."], ac=["**Given** an unplug at step 2 **then** the journal shows 1 done and status failed."], tests=[("AC-1", "save::tests::unplug_mid_save_leaves_journal_and_resume_finishes", "unit")]),
    "DPS-065": dict(path=Y + "save.rs", hardware=True, fr=["Reset, re-dump, compare managed files."], ac=["**Given** a save **then** the journal ends `verified`."], tests=[("AC-1", "save::tests::save_one_key_name_end_to_end (hardware run pending Nilesh's OK)", "unit")]),
    "DPS-066": dict(path=Y + "save.rs", fr=["resume() re-runs from the failed step; folder steps tolerate already-done."], ac=["**Given** the interrupted save **when** resumed **then** verified and no unfinished save remains."], tests=[("AC-1", "save::tests::unplug_mid_save_leaves_journal_and_resume_finishes", "unit")]),
    # E6
    "DPS-070": dict(path=C, hardware=True, fr=["`info`, `goto`, `next`, `prev`."], ac=["**Given** Nilesh's device **when** `dp-cli info` **then** serial 16604A78, firmware 3.0.4 (hardware 12 Dec 2026)."], tests=[("AC-1", "tests::info_and_goto + hardware", "unit + hardware")]),
    "DPS-071": dict(path=C, hardware=True, fr=["`dump [--out]` (read-only), `diff A B`."], ac=["**Given** two dumps **when** diffed **then** No changes (hardware 12 Dec 2026)."], tests=[("AC-1", "tests::dump_then_push_with_confirmation + hardware", "unit + hardware")]),
    "DPS-072": dict(path=C, fr=["`compile in.txt [--out] [--key --allow-abort --dont-repeat --user-header]`, prints lints and 2020 limit errors."], ac=["**Given** `STRING hello` **then** the file equals dp_script::compile output; **given** `IF 1` **then** exit 1 with Missing END_IF."], tests=[("AC-1", "tests::compile_offline", "unit")]),
    "DPS-073": dict(path=C, hardware=True, fr=["Validate, recompile, backup, plan, y/N, apply, verify; --allow-folder-delete for folder deletes."], ac=["**Given** answer N **then** nothing written; **given** a removed profile without the flag **then** refused."], tests=[("AC-1", "tests::dump_then_push_with_confirmation, tests::folder_delete_needs_explicit_flag, tests::push_recompiles_scripts", "unit")]),
    "DPS-074": dict(path="crates/dp-model/tests/fixtures.rs, crates/dp-script/tests/differential.rs", hardware=True, fr=["Ignored tests that read real dumps via DP_CARD_DIR and DP_COMPILER_FIXTURES."], ac=["**Given** Nilesh's dump **then** 179 files round-trip and 85 scripts compile byte-identical to the card's .dsb files."], tests=[("AC-1", "real_card_round_trip, extra_corpus_is_byte_identical", "hardware-data")]),
}
