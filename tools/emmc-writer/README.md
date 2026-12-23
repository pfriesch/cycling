# C606 eMMC writer

Writes `emmc.img` back to the C606's built-in eMMC (3,959,422,976 bytes,
7,733,248 sectors). The RAM program is loaded through ROM download mode and
never writes the 16 MiB flash. The host side holds
`~/projects/magene-oss/.local/usb.lock`, checks the manifest MAC, the sector
count and `emmc.img`'s SHA-256, and always reboots with op 4 (also after an
error).

This directory is self-contained. The backup in
`~/projects/c606-firmware/stock-backup-2026-12-22/` is read-only for this tool; private work files
(live images, CRC lists, logs, restore state) go to `work/` (mode 0700, ignored
by git). Keep the backup and work files private.

## Build

```sh
cd tools/emmc-writer
sh build.sh
```

Builds two RAM images and runs the native safety-gate tests:

- `writer-test.bin`: writes only LBA 5,570,560..5,570,623, hard-coded.
- `writer-full.bin`: allows the whole card (use only for a restore).

## Host commands

Run with esptool 5.6.0; the script only imports esptool for device commands:

```sh
uv run --no-project --with esptool==5.6.0 python emmc_write.py selftest
uv run --no-project --with esptool==5.6.0 python emmc_write.py probe
uv run --no-project --with esptool==5.6.0 python emmc_write.py plan
uv run --no-project --with esptool==5.6.0 python emmc_write.py test --check
uv run --no-project --with esptool==5.6.0 python emmc_write.py test
uv run --no-project --with esptool==5.6.0 python emmc_write.py test --confirm
uv run --no-project --with esptool==5.6.0 python emmc_write.py restore
```

- `selftest` is offline: it compiles `gate.h` natively twice (`-DTEST_IMAGE`
  and full), runs the gate tests and the Python fake-device tests.
- `probe` is read-only: info, two reads of sectors 0..63 and CRC-only reads of
  sectors 0..2047. `--image PATH` selects another RAM image (for example the
  reader's `reader.bin`); `--no-reboot` leaves the device in download mode so
  two images can be compared on the same card state.
- `plan` is read-only: compares every 32 KiB block on the card with
  `emmc.crc32` and prints the differing ranges.
- `test --check` runs checks 1-4 of the small test (geometry, MBR/FAT boot
  sector, free margin, stable window) and saves the window bytes.
- `test` also takes the "before" CRCs and stops before writing.
- `test --confirm` runs the complete approved small write test. It refuses to
  write if any preflight check fails, or if the window is not all zero unless
  `--allow-nonzero-original` is given after telling the owner.
- `restore` writes only differing blocks (including blocks that must become
  zero), writes sector 0 last, saves a new full image of the current card
  first unless `--no-save`, requires typing `RESTORE`, is resumable with
  `--resume` (it re-scans the current card), and finishes with a full CRC
  pass. A full restore has **not** been tested on hardware.

`--port` or `C606_PORT` selects the USB port; otherwise a single
`/dev/cu.usbmodem*` is used. `--backup-dir` defaults to
`~/projects/c606-firmware/stock-backup-2026-12-22/` (also `C606_BACKUP`). Logs and test artifacts
stay in `work/`.

## Device program

`writer.c` starts from `../emmc-reader/reader.c`. `issue()` is the only place
that starts a card command and calls `gate.h`:

- Allowed commands are the reader's set (CMD0, 1, 2, 3, 7, 8, 9, 13, 17, 18,
  23) plus only CMD24 and CMD25. CMD6, 26, 27, 28, 29, 35, 36, 38, 42 and
  everything else are refused.
- The controller's write bit (CMD bit 10) is permitted only for CMD24/CMD25,
  only while armed, only when EXT_CSD cache control is 0 and the sector count
  is 7,733,248, and only when `start + count` (overflow checked) lies inside
  the compiled range.
- Arming needs two requests: op 6 returns a fresh device-generated random
  token; op 7 carries that token. Any error, bad CRC, malformed request, or
  card re-open disarms.
- Op 8 (write) validates the request and replies OK, then the host sends the
  whole block plus its CRC-32. The device checks the CRC before any card
  command, writes with CMD24/CMD25 (CMD23 first when count > 1), waits for
  command/data completion and CMD13 TRAN, reads the block into the second
  buffer and compares every byte before replying. The reply's mask carries
  the readiness wait in milliseconds and a high bit if a timeout recovery
  re-opened the card and verified the block. It never blindly resends a write.

The reader's ops 1-5 keep their meaning. Ops 6-8 are new; an unknown op is
refused and disarms. A request with a bad header CRC is ignored and disarms.

## Small write test

The test window is LBA 5,570,560..5,570,623 (64 sectors, 32 KiB), aligned to
32 MiB inside a free run, far from the MBR, FAT and files. The test never
writes outside it. It passed on 2026-12-23; the owner confirmed after the op 4
reboot that stock starts normally and that rides and maps are present. It writes the existing bytes to one sector, a unique
pattern to one sector, patterns to all 64 sectors, re-opens the card and reads
back, writes the saved original bytes back, re-opens and verifies, then
re-takes all "before" CRCs (sectors 0..2047, the FAT, 32 MiB on each side of
the window, the window itself and every allocated cluster). Only `--confirm`
after the owner's yes may perform the writes.

## Full restore (later, not run here)

`cargo dev stock` restores the main flash only; stock then expects the card
to be formatted if it finds no FAT32. The documented order is:

1. `cargo dev stock`, let stock start (it may format the card).
2. `python emmc_write.py restore` (type `RESTORE`), which overwrites the card.
3. Reboot and check rides, maps and settings.

Rides recorded with our OS are lost unless exported first.
