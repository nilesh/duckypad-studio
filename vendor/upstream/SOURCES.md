# Vendored upstream sources

Copied by `planning/tools/vendor_upstream.sh` (DPS-003). Do not edit these files; re-vendor instead.
All upstream projects are MIT licensed; each folder keeps its LICENSE.

| Folder | Upstream repository | Commit | Commit date | What is used |
| --- | --- | --- | --- | --- |
| `duckyPad/sample_profiles` | dekuNukem/duckyPad | `46dffb33a872035d59ab6c6367c4ac7e158a77e3` | 2026-05-14 | Parser fixtures, keymaps |
| `duckyPad/firmware-evo` | dekuNukem/duckyPad | `46dffb33a872035d59ab6c6367c4ac7e158a77e3` | 2026-05-14 | Firmware 3.0.4 VM opcode table, for the DPS-040 cross-check |
| `DuckStack/ds_compiler` | duckyPad/DuckStack | `ddcad20c3340ba5def67c73a8717ac4b5eb4be42` | 2026-11-19 | Reference compiler (DSVM 2) and sample scripts for differential tests |
| `DPDS-Standard-Library` | duckyPad/DPDS-Standard-Library | `e6cf8eaee0c8c99057a4ab05a074be051e300c2b` | 2026-02-09 | `USE_STDLIB` text |
| `autoswitcher/HID_details.md` | duckyPad/duckyPad-Profile-Autoswitcher | `4908a1c482f5208d24706ee9a5372f8b4eeac755` | 2026-04-15 | HID protocol reference |

Not vendored, read from source during development: duckyPad-Configurator `e8d5d58528265628882324f0ab3f3a55622a9b32` (2026-03-15), firmware source `firmware/evo` at the duckyPad commit above.
