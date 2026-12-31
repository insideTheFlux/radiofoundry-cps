# Changes in the Unofficial RadioFoundry CPS

This is an unofficial, independent editor. It is not made or released by the RadioFoundry project.

## 0.9.0

**Please update.** Three faults of 0.8.0 and earlier could lose data (the first three under Fixed).

This version follows the web Codeplug Editor as of RadioFoundry `cbe7af804` (2026-12-30). The comparison tests pass against it.
What the web editor can do and this one can't is in the [README](README.md#not-here-yet).

The numbers link to the RadioFoundry pull requests or issues about the same thing. Entries without a number are this editor's
own.

### Fixed

- **APRS configurations in the form of the OpenGD77 CPS,** which RadioFoundry uses too since December 27, showed a wrong
  position and symbol and no frequency, and an edit could erase the frequency ([#2332]). They are read and written in that form
  now. A radio with older firmware gets the form it can read.
- **A bracket or a quote in a channel's name** in a qdmr file, such as `Relais [alt` or `Rock 'n Roll`, took all channels after
  it out of the import ([#2193]). One such
  quote in a contact's name made the whole file unreadable.
- **The stock codeplug of a DM-32UV** came over with its first 84 channels, 170 contacts and 28 zones only. All of them come
  now, up to what RadioFoundry holds: 1024 channels, 1024 contacts and 68 zones ([#1511]).
- **The satellite list** was refused whole when one satellite had a catalog number above 99999 ([#1168]).
- The note on scan lists of a stock codeplug said that one channel was in a scan list, however many there were.
- **A damaged first zone** could hide the zones after it in the saved file. Only its impossible channel numbers are left out
  now.
- **A radio that offers to check more than 16 blocks at once** could have been misread. RadioFoundry offers 16.
- **The fallback channel of a trunked system** didn't follow when a CSV table or a CHIRP file replaced the channels, and could name
  another channel afterwards. It follows its channel now, or is taken out with it.
- After a save, the bar at the bottom still named the file that was opened first. It names the saved one now.
- Two libraries for talking to a Linux desktop (zbus, zvariant) had published security holes. They are updated.

### Added

- **Open codeplugs of the OpenGD77 CPS (`.g77`).** Channels, zones, contacts, RX group lists, DTMF contacts, APRS
  configurations, the DMR ID, the callsign and the boot text come along, and you are told what doesn't ([#2333]).

  The file layout was worked out for RadioFoundry in clean-room work by the author of [#2333], without OpenGD77 source code.
  Evidence: [Plan](https://github.com/Jamyn/RadioFoundry/blob/69b9aa56247f1c35de1ddc52c6779f9f5f6c812f/PLAN.md), [Results](https://github.com/Jamyn/RadioFoundry/blob/179b3c78c18b0d64b9aade15e6af2b97e3b2e18f/RESULTS.md), [Layout](https://github.com/Jamyn/RadioFoundry/blob/cb79ce8cb5477112f7f7e9d98cee79f6617c63f1/layout/layout.md), [Audit](https://github.com/Jamyn/RadioFoundry/blob/179b3c78c18b0d64b9aade15e6af2b97e3b2e18f/AUDIT.md).

- **Merge:** adds the channels, zones, contacts, lists and systems of another codeplug to the open one. You see first what
  comes, which channels you have already and which names change. Your name, IDs, settings and keys stay, and Undo takes all of
  it back. It works as the Merge proposed for the web editor ([#2510]), but doesn't update a zone merged before and doesn't load
  from a web address.
- **Compare:** what differs between the open codeplug and one in a file, such as a backup, in words. Records are paired by
  name, so another order or numbering is no difference. It changes nothing, and shows no key.
- **A sheet to print** (Export): the zones with their channels, frequencies, offsets, tones and talkgroups, on a page that opens
  in your browser. It has no DMR ID and no keys.
- **APRS destination (DMR)** on the General tab, with a warning for 5057, which BrandMeister no longer takes ([#2390]).
- **Roaming Site** in Bulk Edit ([#2257]).
- **A CSV export says** when channels are P25, NXDN, YSF, trunked or AES ones, whose settings a CSV file can't hold ([#1140]).

### Changed

- The Systems tab always shows. With a radio that runs no mode with systems, it says so ([#2409]).
- The recommended ham Tier III system asks for the site number. It started at 0, which no site's operator gave you ([#2378]).
- A channel's squelch level says what the radio makes of it: the radio uses a channel's own level since December 27 ([#2143]).

### What was tested

- 3 x 100 cases of random edits, encoded to the same bytes as by the web editor. 3000 made-up `.g77` files, 830 other files and
  222 copies of a radio's memory and backups, many of them damaged, opened or refused as there.
- Stock DM-32UV codeplugs with 200 and with 1500 channels, made up from RadioFoundry's description, and
  about 140 variations of them, most with damage.
- 2000 merges of made-up codeplugs, the same bytes as by the web editor's proposed Merge.
- On a DM-32UV and an AT-D578UV PLUS, through the window: read, a merge, an APRS configuration, a write over secret keys (it asks
  first), a full, made-up factory codeplug of a DM-32UV with 1024 channels (DM-32UV) and a made-up OpenGD77 file (AT-D578UV PLUS). Each write was
  read back with another tool. Then the backup was restored: every block as before, and the radios' own settings too.
- 1.5 million random clicks and keys, and over a million broken or random files and answers, without a crash.
- On Windows and macOS the automatic tests ran and the programs were built. The window was not tried there by hand.

[#1140]: https://github.com/RadioFoundry/RadioFoundry/issues/1140
[#1168]: https://github.com/RadioFoundry/RadioFoundry/pull/1168
[#1511]: https://github.com/RadioFoundry/RadioFoundry/pull/1511
[#2143]: https://github.com/RadioFoundry/RadioFoundry/pull/2143
[#2193]: https://github.com/RadioFoundry/RadioFoundry/pull/2193
[#2257]: https://github.com/RadioFoundry/RadioFoundry/issues/2257
[#2332]: https://github.com/RadioFoundry/RadioFoundry/pull/2332
[#2333]: https://github.com/RadioFoundry/RadioFoundry/pull/2333
[#2378]: https://github.com/RadioFoundry/RadioFoundry/pull/2378
[#2390]: https://github.com/RadioFoundry/RadioFoundry/pull/2390
[#2409]: https://github.com/RadioFoundry/RadioFoundry/pull/2409
[#2510]: https://github.com/RadioFoundry/RadioFoundry/pull/2510

## 0.8.0

**Please update.** Earlier versions could change or lose something without a word: a frequency you typed or imported, an
encryption key in the radio, an edit that no file can hold (see Fixed).

This version follows the web Codeplug Editor as of RadioFoundry `9fe59ad11` (2026-12-26). The comparison tests (41 tests,
3 x 100 random-edit cases, 0 mismatches) pass against it. The web editor can also:

- read and write a radio whose firmware is from before October 18, 2026, and has no fast codeplug protocol.
- prepare the storage of a radio that comes straight from its original firmware. This editor now says when a radio needs it.
- switch a radio from USB network mode to its serial port.
- offer newer firmware.
- show itself in Spanish, Italian or Chinese.

The numbers link to the RadioFoundry pull requests that brought the same thing to the web editor or the website. Entries
without a number are this editor's own, or older than those numbers.

### Fixed

- **Typing a frequency from 650 to 999 MHz** left the channel receive only, without its TX frequency, in all versions up to
  0.7.0: 902.5 begins with 90, which is broadcast FM, and every key was taken at once. Also, a field that can't take what
  you typed gets its old value back. Before, it kept a part of the text.
- **1296 MHz became 296 MHz** in a CHIRP or qdmr import, in all versions up to 0.7.0. A codeplug has no room for 1000 MHz
  or more: such channels are left out now, and the import says how many.
- **A write could take encryption keys from the radio** when the codeplug came from a file saved without them. The radio now
  keeps its keys for every system both have, and you are asked before a key would go or be replaced.
- **A file saved without keys could still hold some:** a deleted one, or one in a settings area that can't be read
  ([#2285]).
- **Edits that no file can hold** were left out of it without a word: a zone or a contact without a name, a contact without
  a DMR ID, more systems than there is room for, or settings beside those of a newer RadioFoundry ([#2285]). A window says so
  now, and the codeplug stays unsaved.
- **The DMR ID database of a file** goes to the radio with the first write. It took a second one ([#280]).
- **A lost or damaged message** between the computer and the radio no longer ends a read or a write ([#2244]). A write that
  stops halfway says that the radio may hold only a part of it, and can be done again.
- **Saving on a full disk** cut off the file that was there. A file is now saved whole or not at all, and a backup is on the
  disk before the radio is written.
- **Copy and paste** work with other programs. In all versions up to 0.7.0 they worked only inside this one.
- **A trunked channel's frequencies** are its system's. Copy, Swap and the table changed them on the screen only; they are
  locked now.
- **A moved channel or zone** takes along what the editor doesn't show, such as the settings of a mode it doesn't know
  ([#2244]).
- **Three faults of 0.7.0** ([#2244]): with "Keep this radio's name, IDs and boot text", a name or ID you had edited was not
  written. Move to put the rows at the next number in use, not at the free one you typed. A CSV file in UTF-8 could be read
  as Windows-1252.
- **Smaller things:** a long message or file name no longer pushes buttons out of the window, and a contact or list without a
  name shows as its number where you choose one.

### Added

- **Satellites:** sends the orbit data and frequencies of up to 10 FM satellites to a radio that tracks them, from AMSAT's
  daily bulletin or a TLE file ([#657]).
- **Open image looks at what a file is.** A stock codeplug of the DM-32UV or the TYT families is converted ([#333]), an empty
  codeplug says that it is one, and firmware or any other file is refused.
- **Radio backups** (`.zip`) of the web installer and copies of a radio's memory open, with the codeplug the radio uses
  ([#2245]). A backup of the AT-D578UV can't be opened: its codeplug is in NAND memory.
- **Trunked systems:** the fallback channel, and what goes along when a zone or channel is shared over the air ([#605]).
- **Report a problem:** a text with the program's last steps, for you to read, change and paste into an issue. File names,
  call signs and IDs are taken out, and the program sends nothing ([#216]).
- **A radio that isn't prepared for RadioFoundry** is told before a write, with what to do.

### Changed

- **Messages are shorter:** counts side by side, one line for each note, and what to do at the end.
- **A saved file has only the codeplug in it.** Remains of deleted records and data of other firmware stay out ([#2285]). So
  do a boot PIN, a programming password and DTMF kill and wake codes, which only other firmware uses: set them again if you
  go back to it. The backup made before a write still has everything.
- **Backups** can be read by your account only: they hold the codeplug's keys.
- **Frequencies below 30 MHz** can be typed.

### What was tested

- **Windows 11, by hand, with a DM-32UV and an AT-D578UV III PLUS:** read, change, write and read again; saving and opening,
  a protected file, a zone without a name, copy and paste, Satellites, Report a problem and typing frequencies. On two test
  builds made just before this version.
- **An Intel Mac (macOS 12.7.6), by hand, with the DM-32UV:** the same, on the last test build.
- **Linux, with both radios, a day earlier:** a trunked system, an AES key and a new channel written and read back, keys kept,
  an ID database of 1,500 and of 25,000 made-up names, and the cable dead for 40 seconds in the middle of a write. Both radios
  were then restored, block for block. Satellites were sent to the DM-32UV. One radio of each, one tester.
- **By machine:** 650,000 random clicks and keys and 370,000 broken files and radio answers never stopped the program, and
  what the window showed was what the saved file held.
- **Apple Silicon:** built, and the tests pass on an Apple Silicon runner. Nobody has tried this version on one yet.
- **After these tests** only the version number changed in the program.

[#216]: https://github.com/RadioFoundry/RadioFoundry/pull/216
[#280]: https://github.com/RadioFoundry/RadioFoundry/pull/280
[#333]: https://github.com/RadioFoundry/RadioFoundry/pull/333
[#605]: https://github.com/RadioFoundry/RadioFoundry/pull/605
[#657]: https://github.com/RadioFoundry/RadioFoundry/pull/657
[#2244]: https://github.com/RadioFoundry/RadioFoundry/pull/2244
[#2245]: https://github.com/RadioFoundry/RadioFoundry/pull/2245
[#2285]: https://github.com/RadioFoundry/RadioFoundry/pull/2285

## 0.7.0

**Please update if your radio holds a DMR ID database.** Versions 0.5.6 to 0.6.0 can erase its names (see Fixed).

This version follows the web Codeplug Editor as of RadioFoundry `d7e27d9a0` (2026-12-23). The comparison tests (35 tests,
3 x 100 random-edit cases, 0 mismatches) pass against it. The web editor can also:

- check what a file is when it is opened. Here a stock codeplug opens without its channels: use Import for it.
- open the radio backups (`.zip`) of the web installer.
- set the fallback channel of a trunked system or channel, and what goes along when a zone or channel on a system is
  shared over the air. Here both stay as they are stored.
- read and write a radio whose firmware is from before October 18, 2026, and has no fast codeplug protocol.
- prepare the storage of a radio that comes straight from its original firmware.
- switch a radio from USB network mode to its serial port.
- offer newer firmware, and make a bug report when something fails.
- show itself in Spanish, Italian or Chinese.

*Corrected on 2026-12-25: this named only the storage before. Earlier versions lack these too.*

The numbers link to the RadioFoundry pull requests that brought the same thing to the web editor. Entries without a
number are this editor's own.

### Fixed

- **The names in a radio's DMR ID database could be erased.** A read took only the database's header, and a second write
  in a row sent that header back as if it were the database, to the same radio or to the next one. Channels, zones,
  contacts and settings were not affected. If it happened to you, build the database again on the ID Database tab: the
  backups don't hold it.
- **A renumbered system** keeps its traffic keys ([#1890]) and its Tier III records ([#1998]).
- **A backup never replaces another one.** Two writes within one second used the same file name.
- **Signaling tones:** the frequency boxes are wide enough for four digits (1400 was shown as 14).
- **CSV and CHIRP files** saved in GBK or Windows-1252 are read ([#2049], [#2180]). "Analog" and "Digital" work as a CSV
  file's mode ([#2122]), and a new channel whose mode can't be read is skipped, not added as FM ([#2093]).
- **CHIRP import:** a channel in the air band is receive only with no tone, whatever its mode ([#1772]).
- **Problems list:** a missing TX contact is a warning only when PTT would fall back to talkgroup 9 ([#2141]).

### Added

- **The DMR ID database is read with the codeplug.** It asks first when that takes 20 seconds or more ([#283]).
- **Unsaved work is kept** when the window is closed or the program or computer stops, and offered at the next start
  ([#86]). The copy holds the codeplug's secret keys; your account alone can read it, and it goes once you save or
  write. New, Open and Read ask before they replace unsaved edits.
- **One codeplug into several radios:** a box in the write window keeps each radio's own name, DMR ID and boot text
  ([#280]), and its P25 and NXDN unit IDs ([#2165]).
- **A Stop button** on reading ([#86]).
- **Tables:** a filter box, and sorting by a click on a heading, on the side lists too ([#86]). Sorting changes only what
  you see.
- **Delete, Move up, Move down, Move to a number and Renumber** on every table, for all of the checked rows. What names a
  moved record follows it ([#86]; Move to a number: [#2164]).
- **Channel settings:** single frequency repeater, talker alias, beeps, power saving, roaming site and fixed location, and
  an APRS configuration in any mode ([#86]).
- **YSF channels:** TX and RX DG-ID, DN or VW voice, and the callsign ([#1358]).
- **Play** for the signaling tones, on the computer's speaker ([#599]).
- **CSV:** the open table alone, or all tables in one `.zip` ([#86]).
- **`codeplug.bin`** for a radio in USB network mode ([#86]).
- **Names in Chinese** are drawn, with a font of the system.
- **The General tab** shows the radio that was read last ([#86]).

### Changed

- **File names** carry the date and time ([#474]), and each CSV export goes into a new folder, so nothing is overwritten.
- **The name in the documents** is now the Unofficial RadioFoundry CPS. The program and its files keep their names.

### What was tested

- **Windows 11 and an Intel Mac**, by hand, on a test build made just before this version: starting, filter and sorting,
  Play, unsaved work, saving and opening, and the CSV `.zip`. No radio was connected in these tests.
- **Baofeng DM-32UV and AnyTone AT-D578UV III PLUS**, from Linux: the new channel settings, YSF channels, Move, Delete,
  Renumber, the keep box and the ID database (5,000 made-up names, two writes in a row) were written and read back. The
  radios were then restored, byte for byte. `codeplug.bin` was tried on the AT-D578UV III PLUS only. One radio of each,
  one tester.
- **Single frequency repeater:** a DM-32UV set up with this editor repeated a test call on the air. The quality of the
  repeated voice was not measured.
- **Apple Silicon:** built, and the tests pass on an Apple Silicon runner. Nobody has tried this version on one yet.
- **After those tests** only one thing changed in the program: how it guesses the encoding of a CSV or CHIRP file that is
  not in UTF-8. It is checked against the web editor, not by hand.

[#86]: https://github.com/RadioFoundry/RadioFoundry/issues/86
[#280]: https://github.com/RadioFoundry/RadioFoundry/pull/280
[#283]: https://github.com/RadioFoundry/RadioFoundry/pull/283
[#474]: https://github.com/RadioFoundry/RadioFoundry/pull/474
[#599]: https://github.com/RadioFoundry/RadioFoundry/pull/599
[#1358]: https://github.com/RadioFoundry/RadioFoundry/pull/1358
[#1772]: https://github.com/RadioFoundry/RadioFoundry/pull/1772
[#1890]: https://github.com/RadioFoundry/RadioFoundry/pull/1890
[#1998]: https://github.com/RadioFoundry/RadioFoundry/pull/1998
[#2049]: https://github.com/RadioFoundry/RadioFoundry/pull/2049
[#2093]: https://github.com/RadioFoundry/RadioFoundry/pull/2093
[#2122]: https://github.com/RadioFoundry/RadioFoundry/pull/2122
[#2141]: https://github.com/RadioFoundry/RadioFoundry/pull/2141
[#2164]: https://github.com/RadioFoundry/RadioFoundry/pull/2164
[#2165]: https://github.com/RadioFoundry/RadioFoundry/pull/2165
[#2180]: https://github.com/RadioFoundry/RadioFoundry/pull/2180

## 0.6.0

Same editor as 0.5.9 plus the additions below. It is level with the web Codeplug Editor as of RadioFoundry
`dd35ee19e` (2026-12-12) in everything but the air band's CHIRP export (below). The comparison tests (30 tests,
3 x 100 random-edit cases, 0 mismatches) pass against it, and the decode, round-trip and export tests also pass on
real codeplugs from two radios.

### Added

- **Duplicate and Bulk Edit on every table**, as in the web editor. Each table (Channels, Contacts, DTMF, APRS, Zones,
  RX Lists) has a check box on every row and a "Pick all" box. Duplicate copies the checked rows, or the selected row,
  to the lowest free numbers, with " +" added to the name. Bulk Edit sets one field on every checked row, and stops
  at the first value it refuses. Zones and RX Lists have Duplicate only. Each is one undo step.
- **Import a Baofeng UV-5R CHIRP image (.img).**
- **Import a stock TYT-family codeplug** (MD-UV380 and MD-380 families).
- **Air band AM in CHIRP CSV.** An AM channel on 108-137 MHz imports as a receive-only channel and exports as AM.
  The web editor does not do this yet (web PR #1772), so exports of air-band channels differ from the web
  editor's until it does.
- **Patch blocks.** A changed block is sent as a patch of what the radio holds, and the ID database refresh the same
  way, so writes are shorter. The result says how many blocks went as patches.
- **Only the modes the connected radio runs** are offered in the mode lists.
- **Mode names as in the web editor.** The mode list and the messages say "DMR Tier III Trunking", "P25 Trunking" and
  "DMR AES-256"; the box that shows a channel's mode and the exports keep the short names (T3, P25T, AES).

### Changed

- **CSV import:** a new channel with an empty or unreadable TX cell is receive only, on its RX frequency.
- **A radio that refuses the connection:** the message carries the radio's whole INFO reply and asks for a report.
- **After a write**, the result goes to the green bar only, in two lines.
- **README:** a short "What you should know" before the download: only changed blocks are written, other firmware is
  untested, and the clean-room statement.

### Radios

- **Baofeng DM-32UV and AnyTone AT-D578UV III PLUS** (both on RadioFoundry firmware): read twice with identical
  results, and a write test of the table edits and of Duplicate and Bulk Edit passed on each, with a fresh read after
  the restore byte-identical to the backup. The ID database refresh as patches passed on the DM-32UV, with the saved
  blocks put back. One radio of each, one tester.
- The new tables and dialogs were tried on Linux only. The Windows and macOS builds are made by the release
  workflow and have not been looked at with the new screens.

## 0.5.9

Same editor as 0.5.8, now also as a macOS app. It is level with the web Codeplug Editor as of RadioFoundry `a4b7d594f`
(2026-12-05): 42 changes were merged upstream after the 0.5.8 match point (`4e24a5e1`), none of them to the web editor,
and the comparison tests (26 tests, 3 x 100 random-edit cases, 0 mismatches) pass against it.

### Added

- **macOS.** `rfcps-0.5.9-macos-aarch64.zip` (Apple Silicon) and `rfcps-0.5.9-macos-x86_64.zip` (Intel), each holding
  `RadioFoundry CPS.app`. The app is not signed or notarized, so macOS blocks it the first time: right-click it and
  choose Open, or run `xattr -dr com.apple.quarantine "RadioFoundry CPS.app"`. A note inside the zip says the same.

### Radios

- **Intel Mac, macOS 12.7.6**: the Intel app opens, finds the USB serial ports, and reads and writes the Baofeng
  DM-32UV (on a CH340 serial cable) and the AnyTone AT-D578UV III PLUS (AT32 version, over its own USB), with each write
  read back and checked. One Mac, one tester.
- **Apple Silicon**: built, and the tests pass on an Apple Silicon runner. One outside tester ran 0.5.9 on an Apple M4
  with a TYT MD-UV390 (issue #4) and reports that it works and reads the radio. Writes and other radios have not been
  reported.

## 0.5.8

Same editor as 0.5.7 (level with the web Codeplug Editor as of RadioFoundry `4e24a5e1`, 2026-11-27; upstream has merged
no editor changes since), plus two additions the web editor does not have and a fix for Windows.

### Added

- **Move a channel up or down.** Select a channel and press Move up or Move down beside Delete channel. The channel
  trades places and numbers with its neighbor in the list, and the selection follows it. Everything that names a
  channel by number follows the trade: zone members, and the fallback channel of a trunked channel or a system, so a
  zone holds the same channels after a move.
- **Zones on the channel form.** Below a channel's fields, a check box for each zone shows whether the channel is in
  it. Ticking one adds the channel at the end of that zone; clearing it takes the channel out. A full zone (80
  channels) can't be ticked. A channel you just added can go straight into its zones without opening the Zones tab.

Both are CPS-only: the web Codeplug Editor has neither. Images written with them are the same as the web editor
would write after the same changes made by hand.

### Radios

- **AnyTone AT-D578UV III PLUS (AT32 version) on Windows 11**: reads and writes checked, on RadioFoundry's bring-up
  build. 0.5.7 listed it as tested on Linux only.

### Fixed

- **Reading an AnyTone AT-D578UV III PLUS (AT32 version) on Windows stopped at block 3 of 35** ("the radio did
  not answer"), every time. The editor now turns the port's DTR line on when it opens it, as Linux always does. Without DTR the radio's
  USB serial port counts the computer as gone and cuts any reply longer than its 512-byte buffer (576 bytes reached
  the computer), so the first block with real data never arrived. Checked on Windows 11 with an AnyTone AT-D578UV
  III PLUS (AT32 version): reads and writes complete. Also: when a reply is late the editor sends one ping and waits once more, a block read that gets no
  reply is asked for again (reading changes nothing), and `RFCPS_TRACE=<file>` logs the link's traffic for a report.

### Checked

- On Windows 11: reads and writes back and forth with an AnyTone AT-D578UV III PLUS (AT32 version), and the DM-32UV
  still reads and writes with DTR on. Move up, Move down and the zone check boxes were used there too, written to the
  DM-32UV.

## 0.5.7

Same editor as 0.5.6 (level with the web Codeplug Editor as of RadioFoundry `4e24a5e1`, 2026-11-27; upstream has merged
no editor changes since), plus one fix.

### Radios

- **AnyTone AT-D578UV III PLUS (AT32 version) added to the tested radios**, on RadioFoundry's bring-up build: read and
  write on Linux. The DM-32UV remains the reference radio; band limits and checks are still its own.

### Fixed

- **"The radio did not answer" on the first try with an AT-D578UV III PLUS (AT32).** The radio loses the reply to the first
  request after a program opens its port (about 3 times in 4; it handles the request, and every later reply arrives),
  so a read or write often failed until it was tried again. The editor now sends a ping or two whose answers it does
  not need right after opening the port, then starts. On a radio that answers the first time this costs one ping.
  Checked on an AT-D578UV III PLUS: 10 reads in a row, all identical (0.5.6: 3 of 5).

### Not checked

- The DM-32UV and Windows with this change: on a radio that answers the first time it only adds one ping.

## 0.5.6

Same editor as 0.5.5 (level with the web Codeplug Editor as of RadioFoundry `4e24a5e1`, 2026-11-27, which has had no
editor changes since), plus one fix.

### Fixed

- **Writing the same codeplug to several radios (issue #2).** After a write, "Write to radio" stayed greyed out because
  the radio now held the codeplug, so a second radio meant saving an image, restarting and reopening it. The write is
  now offered again after each write: it is measured against what the next radio holds, the confirm window says the
  codeplug was not read from that radio, and an ID database is sent again. Writing the same radio twice finds nothing
  to change and says so. Thanks to staffstony, who found this while programming three DM-32UV radios with one
  codeplug and described the workaround and the fix they wanted.

### Not checked

- Anything on a radio: the fix is covered by a unit test and the automated screen tests, not by writing a second
  radio. Windows was not checked.

## 0.5.5

Brings the editor level with the web Codeplug Editor as of RadioFoundry `4e24a5e1` (2026-11-27).

### Fixed

- **P25 trunked systems the radio never transmits on (RadioFoundry #1080).** A WACN from BEE00 to BEEFF, or the system ID
  00A, is one the firmware never transmits on. The editor offered transmit settings that could not take effect and wrote
  the system's transmit flag on. Now such a system is written listen only whatever "Transmit side" says (the choice you
  made is kept and comes back if you change the ID), the qdmr file says `transmit: false` for it, the Systems tab lists
  it as listen only, the Transmit side box is disabled with a notice that names the ID, and the TX columns of its
  control channels and channel plan are hidden (their values are kept). The notice is the web editor's wording.
  The web editor does the same, and a golden test against it now covers the written bytes.

### Changed

- **APRS** (RadioFoundry #1185): the radio now reads the frequency of the APRS record, so an empty frequency means "the
  radio's own setting"; the tab says so.
- **Cables** (RadioFoundry #1127): the AIOC cable (USB 1209:7388) is ranked as a likely programming cable.

### Not checked

- Anything on a radio: the changes are in the editor and its files, and were checked against the web editor and by the
  automated screen tests, not on a screen by eye or on a DM-32UV. Windows was not checked.

## 0.5.4

### Fixed

- **AES keys** (Systems tab): 0.5.3 said the key box shows all 64 hex digits, but at the default window size it cut off
  the last four. Its width now comes from the font, so all 64 show, and the full key was always the one stored and
  written; only the display was short.

## 0.5.3

Fixes found by running the 0.5.2 package on a hidden display and looking at every system and tab.

### Fixed

- **AES keys** (Systems tab): the key box showed about 7 of the 64 hex digits. It was widened, but still cut off the last four at the default
  window size; fixed in 0.5.4.
- **Tone lists** (Channels tab): the "…" button beside a tone field fell into the next column of the channel form, so the
  RX and TX rows did not line up, and in the channel table it was cut off to a sliver. It sits beside its field in the
  form; the table has no button (pick a tone from the list in the form, or type it).
- **P25 trunked systems**: the Sites, Control channels and Channel plan tables had their headings one column off from
  their boxes, and the frequency boxes were cut to the width of their headings (a frequency read "851."). Headings and
  boxes line up, and the boxes show their whole value.
- **Tier III systems**: the Channels table had the same off-by-one headings.
- The note under a system's "Transmit side" said only a new Tier III system can transmit; it now says Tier III, NXDN
  or AES (the web editor starts all three able to transmit).

### Not checked

- Windows. Window sizes below the default (a hidden display without a window manager does not lay a window out again
  when it is resized, so this could not be looked at).

## 0.5.2

Brings the editor level with the web Codeplug Editor as of RadioFoundry `dd67ecd6` (2026-11-24).

### New

- **DMR AES-256 (RadioFoundry #758, #1046).** Channels can use the new AES mode, and the Systems tab has a new DMR
  AES-256 system type.
  - An AES system has a Network ID and a table of AES-256 keys, each with a PI key ID (0 to 255) and 64 hex digits. The
    keys are hidden until you tick **Show AES keys**. A new key starts random, from the operating system's random source,
    and **Generate** replaces one.
  - An AES channel keeps its DMR fields and picks a system and a PI key ID from that system's keys.
  - The Problems list warns about a missing key or system, and about encrypted or scrambled voice on an amateur
    frequency (this now covers an NXDN scrambler key too). Nothing is blocked.
  - A saved image asks before it carries the keys, as it does for NXDN scrambler keys.
  - A qdmr file carries an AES system's network and a channel's PI key ID, never a key.
- **ID Database: remove and cut to fit (#1039, #1048).** A database header the editor can't read is shown and can be
  removed. A database that reaches past the end of the radio's image is flagged before a write, where it used to stop
  with an error, and **Cut to fit** keeps the records that fit, in one undo step.
- **RX Only channels (#946).** On an RX Only channel, or one with its RX in the air band or broadcast FM, the TX
  frequency, TX timeout, TX tone, power, VOX and tone burst are grayed, and the table's cells are blank. The values come
  back when RX Only is cleared. A TX frequency left in a receive-only band by an import stays open to be corrected.
  - The tone fields have a searchable list of the 50 CTCSS tones and 104 DCS codes; a tone can still be typed.
  - The TX timeout is a list: the radio's default, then 15 s steps to 3825 s.
  - A TX frequency typed in a receive-only band says why it was refused.
- **RT Systems cable (#371).** The USB-K4Y cable (vendor id 0x2100, an FTDI chip) is ranked as a likely cable in the
  port list.

### Changed

- The Mode drop-down is taller, so every mode shows.

### Checked

- 297 tests pass. The random-edit comparison with the web editor found 0 differences in 3 seeds of 100 cases and 6 of
  200, about a quarter of them with AES edits.
- Not tried on a real radio, or with the real USB cable.

## 0.5.1

- The recommended ham system dialog has a usable width.
- README: a note on brltty taking the radio's USB cable on Ubuntu.

## 0.5.0

Catches up with the web Codeplug Editor.

- Part 1: names, the CRC flag, listen bands, Tier III options.
- Part 2: NXDN systems, ham systems, the qdmr block.
- File choosers open on their own thread, so the window stays responsive.
- Docs: what was heard with Narrator on Windows and Orca on Linux.

## 0.4.2

- Screen readers: the window has a name, every control is named, and the interface is published to assistive technology.
- Linux: runs on X11 under a Wayland desktop again.
- The Linux tarball includes `install.sh`.

## 0.4.1

- ID Database tab: counts with thousands separators, a clearer source line, wider ID boxes.
- Added `tools/webcompare`: the web editor's side of every golden test, plus the differential and LZ4 tests.
- Notices, AUTHORS, README, plan, and an "adding a radio" page for the public repository.

## 0.4.0

- New **ID Database** tab: build the radio's DMR ID database from a RadioID `user.csv`, download the file from RadioID.net, or fetch users from RadioID's API. Choices are kept.
- **Add from RadioID** on the Contacts tab.
- The database is written in its own session. The radio's own ID lookup is used to check it.
- The editor refuses a radio whose INFO layout is not the one it knows.
- A self-undoing write test for the table edits (developer tool).

## 0.3.0

- New **DTMF** and **APRS** tabs; a channel can pick an APRS configuration. DTMF contacts and APRS configurations are in CSV and qdmr too.
- Systems tab: DMR Tier III systems and channels. The key shows only when asked.
- Note: the radio's firmware reads APRS configuration 1 even when no channel uses it.

## 0.2.0

- New **Systems** tab with P25 trunked systems, and P25T channels. The checks around them are included.
- **Save image** can leave secret keys out.

## 0.1.3

- Channels tab: P25 and NXDN conventional channel modes.
- General tab: the settings area's fields and the unit IDs, with GUI tests.

## 0.1.2

- Command-line modes: `--ports`, `--read`, `--version` and `--help` (headless).
- Windows: command-line modes attach to the parent console.
- Automated GUI tests; the port chooser and General tab have accessible names.

## 0.1.1

- Writing an empty codeplug needs an explicit tick, because it erases the radio's channels, zones and contacts.
- The toolbar is two fixed rows, so resizing the window no longer moves Undo.

## 0.1.0

First release of the RadioFoundry Codeplug Editor, a native (Rust, egui) editor for RadioFoundry radios. Linux (.tar.gz and .deb) and Windows builds.

- Read a codeplug from the radio over the debug link, open and save image files, undo.
- Edit channels, zones, contacts, RX group lists and general settings. Frequency rules follow the web editor.
- Import and export: CHIRP CSV, the web editor's CSV tables, the stock DM-32UV backup, and qdmr YAML.
- Problems list (the web editor's checks), with a one-click RX-only fix for weather channels.
- Write to radio: shows the change list, makes a backup first, writes only the changed blocks, then reads back to verify. Nothing is written when the radio already holds the codeplug.
- Edits are checked against the web editor byte for byte on a real image. A write was tested on a real DM-32UV (Windows write test passed).
