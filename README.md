# Unofficial RadioFoundry CPS

An unofficial, native codeplug editor for [RadioFoundry](https://github.com/RadioFoundry/RadioFoundry) radios, written in Rust: a
Windows 11 `.exe`, a Linux program and a macOS app, no browser. First radio: the DM-32UV.

**This is an unofficial, independent editor.** It is not made or released by the RadioFoundry project; please report its
problems [here](https://github.com/insideTheFlux/radiofoundry-cps/issues), not there. The program's window says RadioFoundry
CPS, and its files are named `rfcps`.

MIT licensed. Anything ported from RadioFoundry keeps its notice (see `LICENSE`, `AUTHORS`, `CONTRIBUTORS` and `NOTICE.md`).

**Tested on two radios:** the Baofeng DM-32UV and the AnyTone AT-D578UV III PLUS (AT32 version, on RadioFoundry's bring-up
build). Other RadioFoundry radios may work, since RadioFoundry's spec says the protocol and the image layout are shared; see
[Adding a radio](docs/adding-a-radio.md).

| System | What was checked |
|---|---|
| Linux | Both radios, read and write. Each write test ended with the backup restored and the radio block for block as it began (0.9.0) |
| Windows 11 | The program itself, and both radios, read and write (0.8.0). 0.9.0: the automatic tests |
| macOS | The program itself, and the DM-32UV, read and write, on an Intel Mac (0.8.0). 0.9.0: the automatic tests. More under [Download](#download) |

## Warning: versions 0.5.6 to 0.6.0 can erase the names in a radio's DMR ID database

If your radio holds a DMR ID database, **a second write in a row can wipe its names**, on the same radio or on the next one.
Channels, zones, contacts and settings are not affected.

- **What to do:** after each write, read the radio again (or open your file again) before you write again. One write after each
  read is safe, and so is a radio without an ID database.
- **If it happened:** the backups don't hold the database. Build it again on the ID Database tab, or in RadioFoundry's web editor.
- **Fixed in 0.7.0.** Please update.

## What you should know

- **Use 0.9.0 or later.** Earlier versions could lose something: the frequency of an APRS configuration, channels after a name
  with a bracket or a quote in a qdmr file, and the later channels of a DM-32UV's stock codeplug. [CHANGELOG.md](CHANGELOG.md) has the details.
- Writes only changed blocks, backup first. Other firmware untested.
- Written from RadioFoundry's `docs/spec/` and the web editor's code. Nothing here is taken from any other radio's
  firmware or CPS source (see [NOTICE.md](NOTICE.md)).

## Download

These are unofficial builds, made here and not by the RadioFoundry project. Get the [latest release](https://github.com/insideTheFlux/radiofoundry-cps/releases/latest): `rfcps-*-linux-x86_64.tar.gz`
and `rfcps_*_amd64.deb` for Linux, `rfcps-*-windows-x86_64.zip` for Windows 11 (unsigned, so SmartScreen asks once), and
`rfcps-*-macos-aarch64.zip` (Apple Silicon) or `rfcps-*-macos-x86_64.zip` (Intel) for macOS. The Mac app is unsigned too:
right-click it and choose Open the first time. On one Intel Mac (macOS 12.7.6) it read and wrote a DM-32UV (0.8.0) and an
AT-D578UV III PLUS (0.5.9). On Apple Silicon one outside tester ran 0.5.9 on an Apple M4 with a TYT MD-UV390 and reports that it
works and reads the radio; writes and other radios have not been reported.
What changed in each version is in [CHANGELOG.md](CHANGELOG.md). Once a month it is compared with RadioFoundry's web Codeplug
Editor; the updates that come out of it are numbered 0.9.1a, 0.9.1b and so on. Each release's notes say which RadioFoundry
commit it was compared with (0.9.0: `cbe7af804`, 0.8.0: `9fe59ad11`). What the web editor can do and this one can't is under
[Not here yet](#not-here-yet).

## What it does

Items marked **(new)** came with 0.9.0.

**Reading and writing**

- Reads a radio's codeplug over its programming cable or USB (the fast codeplug protocol), in under a second. A Stop button
  ends a read. The radio's DMR ID database is read too; when that takes 20 seconds or more it asks first.
- Writes safely: a list of what will change, a backup of the radio's codeplug first, only the changed blocks, a refusal if
  the radio changed since it was read, and a read-back check. A backup never replaces another one.
- Carries on when a message to or from the radio is lost or damaged, or when a plug loses its contact for a moment. A write
  that stops halfway all the same says so, and can be done again.
- Puts one codeplug into several radios. A box in the write window keeps each radio's own name, DMR ID, P25 and NXDN unit IDs
  and boot text; a name or ID you edited is written as edited.
- Checks what a file holds before it opens it. A stock codeplug is converted, a file that is no codeplug (firmware, say) is
  refused, and an empty codeplug says that it is one.
- Opens the codeplug in a radio backup (`.zip`) of RadioFoundry's web installer, and in a copy of a radio's memory, where
  that radio keeps it. A DM-32UV still holds the codeplug of its stock firmware too: the one the radio uses is opened.
  A copy of NAND memory, as the AT-D578UV has, can't be opened: read the radio instead.
- Leaves encryption keys out of a saved file unless you include them, and never leaves an old one behind unnoticed: not one
  that was deleted earlier, not one in a damaged settings area, and none of the radio's own from a dump of its memory.
- Leaves out of a saved file what is no part of the codeplug: remains of deleted records, and data and keys other firmware
  left behind. A boot PIN, a programming password and DTMF kill and wake codes, which only other firmware uses, are not in it
  either: set them again if you go back to that firmware. The backup made before a write has everything.
- Takes no encryption key from a radio without a word. A codeplug from a file, which mostly has none, leaves the radio's own
  in place for every system both have, and asks before one would go or be replaced. The backup made before a write has them,
  and only your account can read it.
- Saves a file whole or not at all: on a full disk the file that was there stays as it was.
- Says so when a file can't hold an edit: a zone without a name, a contact without a DMR ID, more systems than there is room
  for, or a system in a codeplug from a newer RadioFoundry than this editor knows. The edit then stays unsaved.
- Proposes file names with the date and time, and exports CSV tables into a new folder each time, so nothing is overwritten.
- Keeps unsaved edits when the window is closed or the program or computer stops, and offers them at the next start. The copy
  is in `~/RadioFoundry-CPS/drafts` with its secret keys, readable by your account only, and goes once the edits are saved or
  written. New, Open and Read ask before they replace unsaved edits.

**Bringing codeplugs together** **(new)**

- **Merge** adds another codeplug's channels, zones, contacts, RX group lists, DTMF contacts and systems to the open one: a saved
  codeplug, a radio backup, a `.g77`, qdmr or CHIRP file. It shows first what comes, which channels are here already and which
  names get a digit. Nothing that is there changes, but that a trunked system gets the sites it lacks. The other owner's
  name, IDs, settings, APRS configurations and authentication keys stay out, and Undo takes all of it back.
- **Compare** says what differs from a codeplug in a file, such as a backup, by name and in words. It changes nothing.

**Editing**

- Channels, zones, contacts, RX group lists, DTMF contacts, APRS configurations and the general settings (ARS server, IP
  gateway, APRS destination **(new)**, tones and signaling tones), with undo.
- Tables with Duplicate and Bulk Edit, a filter box and sorting by a click on a column's heading. Move up, Move down, Move to
  a number, Delete and Renumber work on every table, on all of the checked rows; what names a moved record follows it.
- An APRS configuration on a channel of any mode.
- A DMR channel's single frequency repeater settings, talker alias and beeps, and a channel's power saving, roaming site and
  fixed location.
- A Problems list with the web editor's checks. On a receive-only channel the transmit fields are grayed; tone fields have a
  searchable list of the CTCSS tones and DCS codes.
- Puts a channel in zones from its own form, which is not in the web editor.
- Names in Chinese (three bytes a character), drawn with a font of the system.
- The web editor's look, light or dark.

**Digital modes**

| Mode | What is edited |
|---|---|
| P25 and NXDN conventional | NAC or RAN, squelch, rate, an NXDN channel's system and transmit key, the unit IDs |
| YSF | TX and RX DG-ID, DN or VW voice, the callsign |
| P25 trunked | Identity, sites, control channels, channel plan. Listen only until you turn the transmit side on |
| DMR Tier III | Network, options, fixed plan, channels, key |
| NXDN conventional systems | Scrambler keys, shown only when asked |
| DMR AES-256 | A PI key ID per channel; the keys, shown only when asked, each started random or filled by Generate |

A trunked system or channel has a fallback channel, which the radio goes to when it can't find the system, and each system
says what goes along when a zone or channel on it is shared over the air.

The recommended ham P25 and Tier III systems can be added from a site's control channel.

**DMR ID database**

- Builds the DMR ID database from a RadioID `user.csv` (downloaded here on a button, fetched for a few regions through
  RadioID's API, or opened from a file; the choices are kept in `~/RadioFoundry-CPS/id-database-settings.json`, never the API
  key; regions, call sign prefixes, name templates), or adds those users as contacts; the database is sent in its own step
  after the codeplug. The program goes online only for this and for the orbit data of satellites, and only when you press the
  button: a download is one request to radioid.net. A database whose header the editor cannot read is shown and can be
  removed; one that is too big for the radio's image is flagged before a write, and **Cut to fit** keeps the records that
  fit. On a radio whose firmware takes patch blocks, a refresh sends only what changed since the last database written: the
  editor keeps a copy of it in `~/RadioFoundry-CPS/iddb-cache-*.bin` (public RadioID data, a megabyte or two; delete it any
  time), and uses a block of it only where its checksum is the radio's.

- A codeplug opened from a file sends its database along with a write, unless you clear its box in the write window. One the
  radio has no room for is refused before anything is written.

**Satellites**

- Sends FM satellites to a radio that tracks them, up to 10 at a time: their orbit data, from AMSAT's daily bulletin (one
  request to amsat.org when you press the button) or from a TLE file, and their frequencies, the same as on RadioFoundry's
  website. The radio then shows when they pass and corrects the frequencies as they move.
- Shows how old each satellite's orbit data is and doesn't send data older than 30 days. The radio is read back afterwards.
  Its codeplug is not touched, and none has to be open. Your choice is kept in `~/RadioFoundry-CPS/satellites.json`.
- Needs a radio with both 2 m and 70 cm and a display, and firmware that tracks satellites: RadioFoundry's builds do, but for
  the AT-D578UV's. A radio that can't is told apart before anything is sent.

**When something goes wrong**

- **Report a problem**, in the toolbar and beside a failed read or write, opens a text with what the program did last: its
  version, the system, the ports, the radio's firmware, the last steps and what became of the requests to the radio. You say
  what happened, copy it and paste it into an issue here. Nothing is sent by the program.
- File names, call signs, IDs and mail addresses are taken out of it, and it never holds the codeplug or its keys. You can
  read and change all of it before you copy it.
- If the program ever stops by itself, the next start says so and the report has the details
  (`~/RadioFoundry-CPS/last-crash.txt`).

**Import and export**

| Format | Import | Export |
|---|---|---|
| CSV tables | yes, also saved in GBK or Windows-1252, and with "Analog" or "Digital" as the mode, or all in one `.zip` | yes: a folder, or one `.zip` or the open table |
| `codeplug.bin` for a radio in USB network mode (TFTP) | no: open it as a codeplug image | yes, with the DMR ID database |
| CHIRP CSV | yes, channels only; an air band channel is receive only | yes |
| qdmr YAML | yes | yes |
| Baofeng UV-5R CHIRP image (`.img`) | yes, channels only | no |
| Codeplug of the OpenGD77 CPS (`.g77`) | opened directly **(new)** | no |
| Sheet to print (a web page) | no | yes: the zones and their channels, without the DMR ID and keys **(new)** |
| Stock DM-32UV backup (the web installer's `.zip`) | yes, or opened directly | no |
| Stock TYT-family codeplug (MD-UV380 and MD-380 families: the radio's flash, or an MD-380 `.rdt`) | yes, or opened directly; checked on made-up files, not on a real radio's | no |

The `.g77` file layout was worked out for RadioFoundry in clean-room work by the author of [#2333](https://github.com/RadioFoundry/RadioFoundry/pull/2333), without OpenGD77
source code.

Evidence: [Plan](https://github.com/Jamyn/RadioFoundry/blob/69b9aa56247f1c35de1ddc52c6779f9f5f6c812f/PLAN.md), [Results](https://github.com/Jamyn/RadioFoundry/blob/179b3c78c18b0d64b9aade15e6af2b97e3b2e18f/RESULTS.md), [Layout](https://github.com/Jamyn/RadioFoundry/blob/cb79ce8cb5477112f7f7e9d98cee79f6617c63f1/layout/layout.md), [Audit](https://github.com/Jamyn/RadioFoundry/blob/179b3c78c18b0d64b9aade15e6af2b97e3b2e18f/AUDIT.md).

A stock DM-32UV codeplug can hold more than RadioFoundry does (1024 channels, 1024 contacts, 68 zones). What is past that is left
out and counted, so have the zones that matter most at the front of the list. A CSV file holds FM and DMR channels only: an
export says when there are others, whose settings only a codeplug or qdmr file keeps **(new)**.

CSV, CHIRP and qdmr files work in both editors. A qdmr file carries the systems and channel modes in a `radioFoundry` block
that qdmr ignores (keys are never written). A codeplug has no room for a frequency of 1000 MHz or more: such channels are left
out of a CHIRP or qdmr import, which says how many.

### Not here yet

The web editor can also:

- read and write a radio whose firmware is from before October 18, 2026, and has no fast codeplug protocol.
- prepare the storage of a radio that comes straight from its original firmware. This editor says when a radio needs that,
  and what to do.
- switch a radio from USB network mode to its serial port.
- offer newer firmware.
- show itself in Spanish, Italian or Chinese.

The Merge proposed for the web editor can also update a zone that was merged before, and load a codeplug from a web address.

RadioFoundry's satellite page can also save its data as a bundle for the command line tool; this editor only sends it.

## Screenshots

All use an invented codeplug (no real radio, call signs, names or keys), which `tools/webcompare/demo-codeplug.mjs` makes. Only the
satellites are real: their orbit data come from AMSAT.

![The Channels tab in the dark theme: a table of 26 channels with name, RX and TX frequency, mode, power, tones and TX contact, and on the right the form of channel 5, "County DMR TG9".](docs/images/channels.png)

![The same Channels tab in the light theme.](docs/images/channels-light.png)

![The Channels tab with "dmr" in the filter box and the rows sorted by name: six channels are left.](docs/images/filter-sort.png)

![The whole form of a DMR channel: its basic settings, then color code, timeslot, TX contact, RX group list, talker alias and beeps, and the single frequency repeater settings with role, framing, inbound timeslot, hang time and color code.](docs/images/dmr-channel.png)

![The Zones tab: six zones on the left, sorted by how many channels they have, and the seven channels of the zone "County" on the right.](docs/images/zones.png)

![The Contacts tab: a table of ten contacts with name, DMR ID, call type and timeslot, such as Local, Statewide, Sunday Net and All Call.](docs/images/contacts.png)

![The ID Database tab: the codeplug holds a compact DMR ID database of 1,800 records, and below it the four steps to build one from RadioID.net (users, regions, filters and text).](docs/images/id-database.png)

![The signaling tones on the General tab: the start of a transmission with a Play button, its length of 280 ms, a picture of its three rising steps and the table of their frequencies and lengths.](docs/images/signaling-tones.png)

![The Write to radio window: "This replaces the codeplug on the radio", with a box to keep this radio's name, IDs and boot text and a ticked box to send the codeplug's DMR ID database of 1,800 names too.](docs/images/write.png)

![The window at the next start, "Unsaved work was found": the codeplug test-county.bin with 26 channels, 6 zones and 10 contacts, and the buttons Restore, Delete and Not now.](docs/images/restore.png)

![The Satellites window after a download from AMSAT: a table of FM satellites with their frequencies, tone and the age of their orbit data. ISS, SO-50 and AO-91 are ticked; the data of IO-86 are 161 days old, too old to send.](docs/images/satellites.png)

![The Report a problem window: a box for what happened, and below it what the program knows, with its version, the system, counts of the open codeplug and the last steps. File names are taken out. The buttons are Copy the report, Open the GitHub page and Close.](docs/images/report.png)

![The Systems tab with a recommended ham Tier III system: network model Huge, NET 1, category A, color code 1, registration with the talkgroups on, and channel 1, "County Repeater", as its fallback channel.](docs/images/ham-system.png)

![The Systems tab with the NXDN conventional system "County NXDN": its name, transmit side and radio ID, and a table of two scrambler keys whose seeds are hidden and shown as "Set".](docs/images/nxdn-keys.png)

![The form of channel 26, "Fire AES 1", in AES mode: its DMR fields and, below them, the DMR AES-256 section with the system "County Fire AES" and key 9.](docs/images/aes-channel.png)

![The Systems tab with the DMR AES-256 system "County Fire AES": network ID 7 and a table where PI key ID 9 shows its key as "Set", with the buttons Generate and Remove and the box Show AES keys unticked.](docs/images/aes-system.png)

![The searchable list of CTCSS tones and DCS codes, open beside the RX Tone field of an FM channel.](docs/images/tone-list.png)

## Screen readers

The program publishes every control to screen readers (AccessKit: UI Automation on Windows, AT-SPI on Linux), with a
name on each table cell and field ("RX MHz, channel 5"). Listened to with Narrator on Windows 11 using the keyboard: the
tables, drop-downs, check boxes, menus, dialogs and tabs all work, and adding and deleting a channel works. Use Tab and
the arrow keys; a mouse click on a drop-down is not announced. Also tried with Orca on Ubuntu (GNOME): drop-downs, menus, dialogs and check boxes work. If
the focus ever leaves a check box after you toggle it (seen once on Windows, not reproduced), Tab back to it and tell us. Tell us what you find.

## Run

```
cargo run -p rfcps            # the editor
cargo test --workspace        # the tests (no radio needed)
```

Without a window: `rfcps --ports` lists serial ports (a likely radio cable is marked: FTDI, CH340, CH9102, CP210x, Prolific, the RT Systems USB-K4Y and the open-firmware radios' own USB serial), `rfcps --read PORT out.bin` saves the radio's codeplug to a file (read only), `rfcps --help` shows the rest.

On Linux, to use a serial port add your user to the `dialout` group (`sudo usermod -aG dialout $USER`) and log in again.

If the radio's cable does not appear as a port at all (no `/dev/ttyUSB0` when it is plugged in), some Ubuntu versions run `brltty`, a braille-display service that takes over USB serial cables with the CH340 chip; removing it (`sudo apt remove brltty`) brings the port back. This has not been tried on a fresh install here, so treat it as a known cause, not a certain one. A screen reader user who needs `brltty` should leave it installed and check `dmesg` for what claimed the cable.

On a Wayland desktop (the Ubuntu default) the window runs on X11 through XWayland, so the desktop draws its normal title
bar and buttons (a native Wayland window gets a plain frame there). `RFCPS_WAYLAND=1 rfcps` keeps native Wayland.

## Packages

| Platform | How |
|---|---|
| Linux (Ubuntu, Debian) | `packaging/build-linux.sh` makes `dist/*.tar.gz` and `dist/*.deb`; the tarball has an `install.sh` (per user, or `PREFIX=/usr/local sudo ./install.sh`; `./install.sh uninstall` removes it) |
| Windows 11 | on a Windows computer with Rust and the Visual Studio C++ Build Tools: `powershell -ExecutionPolicy Bypass -File packaging\build-windows.ps1` makes `dist\*.zip` with `rfcps.exe` |
| macOS | on a Mac with Rust: `packaging/build-macos.sh aarch64` (Apple Silicon) or `packaging/build-macos.sh x86_64` (Intel) makes `dist/*.zip` with the app |
| All three | `.github/workflows/release.yml` builds and tests them on GitHub when it is run, or when a `v*` tag is pushed |

Windows: the radio's cable needs its serial driver (FTDI or CH340); Windows 11 usually installs it by itself. An unsigned
program makes SmartScreen ask "Run anyway?" once.

## Layout

| Crate | Holds |
|---|---|
| `rfcps-core` | the codeplug as data: the image format, validation, diff, CSV, CHIRP, qdmr YAML, the stock DM-32UV and TYT-family imports, the CHIRP image reader. No I/O |
| `rfcps-link` | the serial link: the debug link's frames, the fast codeplug read and write, and a software radio for tests |
| `rfcps` | the window |

See `PLAN.md` for scope and status, `docs/testing.md` for how the tests work (and `tools/webcompare/` to check the parity
with the web editor yourself), and `docs/adding-a-radio.md` for trying another radio.
