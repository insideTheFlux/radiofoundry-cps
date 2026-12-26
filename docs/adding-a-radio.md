# Adding a radio

The Unofficial RadioFoundry CPS is tested on two radios, the DM-32UV and the AT-D578UV III PLUS. Whether it works on
another RadioFoundry radio is not known: it has not been tried. This page says what the code assumes and what to check,
so a second radio can be tried safely.

## What the code assumes

The fast codeplug protocol (`docs/spec/cps-fast.md` in the RadioFoundry repository) works in *image offsets*: the
EEPROM image starts at 0, the flash image at 0x20000 ("on every radio so far"), and the radio adds its own base
address, so a host never needs it. The image layout is the open-firmware CPS layout (`open-firmware-cps.md` 7), shared
with qdmr's MK22 and UV380 families. So, on paper, a RadioFoundry radio that speaks the fast protocol with the same INFO
reply looks the same to this editor.

The editor checks that before it reads or writes (`Info::check_layout` in `crates/link/src/fast.rs`). It refuses a radio
unless its INFO reply says: protocol version 1, 4 KB blocks, the flash image at 0x20000, an EEPROM image of 0x10000
bytes, and an image that reaches at least the end of the editor's regions. A radio that answers differently is refused
with a message that says what differs. Nothing is read or written.

## What may differ between radios

| Where | What | Notes |
|---|---|---|
| The INFO reply | image end, staging area, data per write | read from the radio each time; the ID database takes its room from the image end |
| The VERSION features | P25, NXDN, DMR trunking, AES, `IDDB_COMPACT` | read once when the codeplug is read from the radio. `IDDB_COMPACT` chooses the database format. The mode picker, the Systems tab and its add buttons offer only the modes the radio runs plus those the codeplug already has (as the web editor does), and a channel of a mode the radio lacks gets a warning. A codeplug opened from a file offers every mode |
| `crates/core/src/image.rs`, `records.rs` | the regions a read takes and every record's address | the open-firmware layout, so expected to be shared; not checked on another radio |
| `crates/core/src/stock_dm32.rs`, `stock_tyt.rs` | the imports of a stock DM-32UV backup and of a stock TYT-family codeplug (MD-UV380 and MD-380 families) | each radio family has its own stock format; only these two are imported. The TYT one is checked against the web editor on made-up files, not on a real radio's |
| `crates/core/src/detect.rs`, `RADIOS` | where the radio keeps its codeplug in its memory chip | needed to open its backup or a copy of its memory, not to read or write it. The names and addresses are RadioFoundry's (`tools/boards.py`); `tools/webcompare/run-all.sh` fails when RadioFoundry has a radio this list lacks |
| `crates/link/src/radio.rs` | the USB chips offered as likely radios (CH340, CH9102) | a cable with another chip is still listed under "show all ports" |
| `crates/core/src/freqs.rs`, `problems.rs` | band limits and checks | there is no per-radio band check: the editor passes no band list to `validate`, and the web editor's check is not fed one either (its radio table has the bands as display text only). The listen-only bands (air band, broadcast FM) are fixed ranges |

## How to try a radio

1. Use a radio whose codeplug you can restore, and make a backup first. A different firmware version can change what is
   safe to write.
2. Read only: `rfcps --read PORT out.bin`. If the editor refuses the radio, the message says which INFO value differs.
   Send that message in an issue; it is the most useful result.
3. Open the image in the editor and look at it: the counts, names and zones should match what the radio shows.
4. Compare with the web editor's decode of the same image, as `docs/testing.md` and `tools/webcompare/` describe
   (`RFCPS_IMAGE` and `RFCPS_GOLDEN`).
5. Write only after steps 2 to 4 look right, one small change at a time, with the backup beside you. The editor writes only
   the blocks that differ, saves a backup of the radio's codeplug first and reads the radio back; the self-undoing tests in
   `crates/link/examples/` (`edit_test`, `iddb_test`) show how to try a write and restore it.

## Tested radios

| Radio | Read | Write | Notes |
|---|---|---|---|
| DM-32UV | yes | yes | Windows 11 and Linux, over its USB cable (CH340) |
| AT-D578UV III PLUS (AT32) | yes | yes | Linux, over its USB port, on RadioFoundry's bring-up build (not yet merged). Its first reply after the port opens is often lost; 0.5.7 handles that. Band limits and checks are still the DM-32UV's |

Report a result for another radio in an issue: the model and firmware version, what you tried and what the editor said.
