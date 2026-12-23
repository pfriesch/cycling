#!/usr/bin/env python3
"""Host side of the C606 eMMC writer.

Commands:
  selftest  offline tests (native safety-gate test + Python fake-device tests)
  probe     read-only info/read/CRC pass with a writer or reader RAM image
  plan      read-only: compare the card with emmc.crc32 and list differing blocks
  test      eMMC write test in the 64-sector free window (LBA 5,570,560..5,570,623)
  restore   write emmc.img back to the C606 (full restore; typed confirmation)

The RAM program never writes flash. Every device session holds the shared
usb.lock, checks the manifest identity, and finishes by rebooting with op 4.
The backup folder is read-only for this tool; private work files go to work/.
"""
import argparse
import fcntl
import glob
import hashlib
import json
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
DEFAULT_BACKUP = os.environ.get(
    "C606_BACKUP", os.path.expanduser("~/projects/c606-firmware/stock-backup-2026-12-22")
)
LOCK = os.path.expanduser("~/projects/magene-oss/.local/usb.lock")
DEFAULT_PORT = "/dev/cu.usbmodem14501"
DEFAULT_WORK = os.path.join(HERE, "work")

SECTORS = 7733248
BLOCK_SECTORS = 64
BLOCK_BYTES = BLOCK_SECTORS * 512
TOTAL_BLOCKS = SECTORS // BLOCK_SECTORS
IMAGE_SHA256 = "e5bd47ac399f623fedd7957edd0920e472e831d59df50bed29fc5e08d22e6a4b"

PART_START = 63
RESERVED_SECTORS = 32
FAT_START = PART_START + RESERVED_SECTORS  # 95
FAT_SECTORS = 1888
DATA_START = FAT_START + FAT_SECTORS  # 1983
SECTORS_PER_CLUSTER = 32
CLUSTER_COUNT = 241602
ROOT_CLUSTER = 2

WINDOW_START = 5570560
WINDOW_COUNT = 64
MARGIN = 65536  # 32 MiB in sectors
FAT_MARGIN_START = WINDOW_START - MARGIN  # 5,505,024
FAT_MARGIN_END_EXCL = WINDOW_START + WINDOW_COUNT + MARGIN  # 5,636,160

STATUS_NAMES = {
    0: "ok",
    1: "timeout",
    2: "response",
    3: "data",
    4: "dma",
    5: "card",
    6: "refused",
    7: "range",
    8: "bad_crc",
    9: "verify",
    10: "state",
}


class ProtocolError(Exception):
    pass


class Lost(Exception):
    pass


class DeviceError(Exception):
    def __init__(self, status, context=""):
        self.status = status
        self.context = context
        name = STATUS_NAMES.get(status, "?")
        super().__init__(f"device error {status} ({name}){': ' + context if context else ''}")


class PreflightError(Exception):
    pass


def log(msg, *args):
    text = msg % args if args else str(msg)
    print(time.strftime("%H:%M:%S"), text, flush=True)


def make_file_logger(path):
    def emit(msg, *args):
        text = msg % args if args else str(msg)
        line = f"{time.strftime('%Y-%m-%d %H:%M:%S')} {text}"
        print(line, flush=True)
        fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
        with os.fdopen(fd, "a", encoding="utf-8") as f:
            f.write(line + "\n")
            f.flush()
            os.fsync(f.fileno())

    return emit


def resolve_port(explicit=None):
    if explicit:
        return explicit
    env = os.environ.get("C606_PORT")
    if env:
        return env
    if os.path.exists(DEFAULT_PORT):
        return DEFAULT_PORT
    ports = sorted(glob.glob("/dev/cu.usbmodem*"))
    if len(ports) == 1:
        return ports[0]
    if not ports:
        raise SystemExit("no /dev/cu.usbmodem* device; connect the C606 or pass --port")
    raise SystemExit("multiple /dev/cu.usbmodem* devices; pass --port")


def encode_request(op, a=0, b=0):
    q = struct.pack("<III", op, a, b)
    return b"C6RQ" + q + struct.pack("<I", zlib.crc32(q) & 0xFFFFFFFF)


def parse_frame(header):
    if len(header) != 28:
        raise ProtocolError("short response frame")
    w = struct.unpack("<7I", header)
    if header[:4] != b"C6RP":
        raise ProtocolError("bad response magic")
    if (zlib.crc32(header[:24]) & 0xFFFFFFFF) != w[6]:
        raise ProtocolError("bad response header crc")
    return w[1], w[2], w[3], w[4], w[5]


class Writer:
    """One download-mode session running writer-test.bin or writer-full.bin."""

    def __init__(self, image, identity=None, port=None):
        self.lock = open(LOCK, "a")
        try:
            fcntl.flock(self.lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            self.lock.close()
            raise SystemExit(f"device lock is held: {LOCK}")
        self.image = image
        self.p = None
        self.esp = None
        try:
            from esptool.cmds import detect_chip, load_ram

            esp = detect_chip(port, connect_mode="default-reset")
            self.esp = esp
            if esp.CHIP_NAME != "ESP32-S3" or esp.IS_STUB:
                raise SystemExit("unexpected chip or stub")
            mac = ":".join("%02x" % b for b in esp.read_mac())
            if identity and mac != identity.lower():
                esp.watchdog_reset()
                raise SystemExit("not the backed-up C606")
            load_ram(esp, image)
            self.p = esp._port
            self.p.timeout = 5
            self.p.write_timeout = 10
            time.sleep(1.8)
            self.p.reset_input_buffer()
        except BaseException:
            try:
                self.lock.close()
            except Exception:
                pass
            raise

    def req(self, op, a=0, b=0):
        self.p.write(encode_request(op, a, b))

    def get(self, n):
        data = self.p.read(n)
        if len(data) != n:
            raise Lost(f"short read {len(data)}/{n}")
        return data

    def frame(self):
        return parse_frame(self.get(28))

    def info(self):
        self.req(1)
        st, sec, _, _, crc = self.frame()
        regs = self.get(36)
        ext = self.get(512)
        if (zlib.crc32(ext) & 0xFFFFFFFF) != crc:
            raise Lost("ext_csd crc")
        return st, sec, regs, ext

    def stream(self, start, count, data):
        self.req(2 if data else 3, start, count)
        at = start
        while at < start + count:
            st, sec, n, mask, crc = self.frame()
            if st or sec != at:
                raise Lost(f"reader status {st} at {sec}, expected {at}")
            if n <= 0 or n % 8:
                raise ProtocolError(f"bad frame sector count {n}")
            out = b""
            if data:
                out = b"".join(
                    self.get(1) * 4096 if (mask >> i) & 1 else self.get(4096)
                    for i in range(n // 8)
                )
                if (zlib.crc32(out) & 0xFFFFFFFF) != crc:
                    raise Lost(f"payload crc at {at}")
            yield at, n, crc, out
            at += n

    def read_block(self, start, count):
        if count <= 0 or count % 8:
            raise ValueError("device reads require a positive multiple of 8 sectors")
        return b"".join(out for _, _, _, out in self.stream(start, count, True))

    def arm(self):
        self.req(6)
        st, token, _, _, _ = self.frame()
        if st:
            raise DeviceError(st, "token request")
        if token == 0:
            raise ProtocolError("device returned a zero token")
        self.req(7, token, 0)
        st, _, _, _, _ = self.frame()
        if st:
            raise DeviceError(st, "arm request")

    def write_block(self, start, count, data):
        if count < 1 or count > BLOCK_SECTORS:
            raise ValueError("write count outside 1..64")
        if len(data) != count * 512:
            raise ValueError("write byte count does not match sector count")
        self.req(8, start, count)
        st, sec, n, mask, crc = self.frame()
        if st:
            raise DeviceError(st, f"write prepare LBA {start} x{count}")
        if sec != start or n != count:
            raise ProtocolError("write prepare reply does not match request")
        self.p.write(data + struct.pack("<I", zlib.crc32(data) & 0xFFFFFFFF))
        st, sec, n, mask, crc = self.frame()
        if st:
            raise DeviceError(st, f"write LBA {start} x{count}")
        if sec != start or n != count:
            raise ProtocolError("write reply does not match request")
        want = zlib.crc32(data) & 0xFFFFFFFF
        if crc != want:
            raise ProtocolError("write reply data crc mismatch")
        wait_ms = mask & 0x7FFFFFFF
        recovered = bool(mask & 0x80000000)
        return wait_ms, recovered

    def reopen(self):
        self.req(5)
        st, _, _, _, _ = self.frame()
        if st:
            raise DeviceError(st, "card re-open")

    def recover(self):
        time.sleep(6)
        self.p.reset_input_buffer()
        self.reopen()

    def reset(self):
        try:
            self.req(4)
            st, _, _, _, _ = self.frame()
            if st:
                raise DeviceError(st, "reboot")
        finally:
            self.close()

    def close(self):
        try:
            if self.p:
                self.p.close()
        except Exception:
            pass
        try:
            if self.lock:
                self.lock.close()
        except Exception:
            pass
        self.p = None
        self.lock = None


def load_identity(backup):
    with open(os.path.join(backup, "manifest.json"), "r", encoding="utf-8") as f:
        return json.load(f)["identity"]


def verify_backup_image(path, log=log):
    size = os.path.getsize(path)
    if size != SECTORS * 512:
        raise RuntimeError(f"image size {size} is not {SECTORS * 512}")
    h = hashlib.sha256()
    with open(path, "rb") as f:
        while True:
            chunk = f.read(1 << 20)
            if not chunk:
                break
            h.update(chunk)
    if h.hexdigest() != IMAGE_SHA256:
        raise RuntimeError("emmc.img SHA-256 does not match the handoff value")
    log("backup image SHA-256 matches")


def load_crc_file(path, blocks=TOTAL_BLOCKS):
    with open(path, "rb") as f:
        data = f.read()
    if len(data) != blocks * 4:
        raise RuntimeError(f"crc file has {len(data)} bytes, expected {blocks * 4}")
    return [v[0] for v in struct.iter_unpack("<I", data)]


def read_image_range(path, offset, length):
    with open(path, "rb") as f:
        f.seek(offset)
        data = f.read(length)
    if len(data) != length:
        raise RuntimeError("short image read")
    return data


def read_image_block(path, block):
    return read_image_range(path, block * BLOCK_BYTES, BLOCK_BYTES)


def ensure_workdir(path):
    os.makedirs(path, mode=0o700, exist_ok=True)
    os.chmod(path, 0o700)
    return path


def atomic_write_bytes(path, data, mode=0o600):
    tmp = f"{path}.tmp.{os.getpid()}"
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, mode)
    try:
        os.write(fd, data)
        os.fsync(fd)
    finally:
        os.close(fd)
    os.chmod(tmp, mode)
    os.replace(tmp, path)


def atomic_write_json(path, obj):
    tmp = f"{path}.tmp.{os.getpid()}"
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump(obj, f, indent=2, sort_keys=True)
            f.write("\n")
            f.flush()
            os.fsync(f.fileno())
    except BaseException:
        try:
            os.unlink(tmp)
        except Exception:
            pass
        raise
    os.chmod(tmp, 0o600)
    os.replace(tmp, path)


def check_live_card(device, log=log):
    st, sectors, regs, ext = device.info()
    if st:
        raise PreflightError(f"card open returned status {st}")
    if sectors != SECTORS:
        raise PreflightError(f"sector count {sectors} is not {SECTORS}")
    if ext[33] != 0:
        raise PreflightError(f"EXT_CSD cache control is {ext[33]}, not 0")
    if ext[179] != 0:
        raise PreflightError(f"EXT_CSD partition config is {ext[179]}, not 0")
    if ext[226] != 16:
        raise PreflightError(f"EXT_CSD boot size mult is {ext[226]}, not 16")
    if any(ext[143:155]):
        raise PreflightError("EXT_CSD reports a general-purpose partition")
    log(
        "card: %d sectors, cache_ctrl=%d partition_config=%d boot_mult=%d",
        sectors,
        ext[33],
        ext[179],
        ext[226],
    )
    return ext


def check_boot_sector(extract, source):
    bps = struct.unpack_from("<H", extract, 11)[0]
    spc = extract[13]
    reserved = struct.unpack_from("<H", extract, 14)[0]
    fat_count = extract[16]
    fat_sectors = struct.unpack_from("<I", extract, 36)[0]
    hidden = struct.unpack_from("<I", extract, 28)[0]
    total = struct.unpack_from("<I", extract, 32)[0]
    root_cluster = struct.unpack_from("<I", extract, 44)[0]
    if (
        bps != 512
        or spc != SECTORS_PER_CLUSTER
        or reserved != RESERVED_SECTORS
        or fat_count != 1
        or fat_sectors != FAT_SECTORS
        or hidden != PART_START
        or total != SECTORS - PART_START
        or root_cluster != ROOT_CLUSTER
    ):
        raise PreflightError(f"{source} FAT32 boot sector changed")


def check_mbr_and_fat_boot(live0, image0):
    if live0[0:512] != image0[0:512]:
        raise PreflightError("live MBR differs from emmc.img")
    if live0[63 * 512 : 64 * 512] != image0[63 * 512 : 64 * 512]:
        raise PreflightError("live FAT32 boot sector differs from emmc.img")
    mbr = live0[0:512]
    if mbr[510:512] != b"\x55\xaa":
        raise PreflightError("MBR signature missing")
    part = mbr[446:462]
    if (
        part[0] != 0
        or part[4] != 0x0C
        or struct.unpack_from("<I", part, 8)[0] != PART_START
        or struct.unpack_from("<I", part, 12)[0] != SECTORS - PART_START
    ):
        raise PreflightError("MBR partition entry changed")
    check_boot_sector(live0[63 * 512 : 64 * 512], "live")
    check_boot_sector(image0[63 * 512 : 64 * 512], "image")


def fat_entries(fat):
    need = (CLUSTER_COUNT + 2) * 4
    if len(fat) < need:
        raise PreflightError("live FAT is shorter than expected")
    return struct.unpack_from("<%dI" % (CLUSTER_COUNT + 2), fat, 0)


def check_fat_margin_free(fat):
    entries = fat_entries(fat)
    first_cluster = (FAT_MARGIN_START - DATA_START) // SECTORS_PER_CLUSTER + 2
    last_lba = FAT_MARGIN_END_EXCL - 1
    last_cluster = (last_lba - DATA_START) // SECTORS_PER_CLUSTER + 2
    if first_cluster < 2 or last_cluster >= CLUSTER_COUNT + 2:
        raise PreflightError("FAT margin cluster range outside the volume")
    for c in range(first_cluster, last_cluster + 1):
        if (entries[c] & 0x0FFFFFFF) != 0:
            raise PreflightError(
                f"cluster {c} in the 32 MiB margin is not free (entry 0x{entries[c]:08x})"
            )
    return first_cluster, last_cluster


def allocated_sector_runs(fat):
    entries = fat_entries(fat)
    runs = []
    start = None
    for c in range(2, CLUSTER_COUNT + 2):
        allocated = (entries[c] & 0x0FFFFFFF) != 0
        if allocated and start is None:
            start = c
        elif not allocated and start is not None:
            runs.append((start, c - start))
            start = None
    if start is not None:
        runs.append((start, CLUSTER_COUNT + 2 - start))
    out = []
    for cluster_start, nclusters in runs:
        lba = DATA_START + (cluster_start - 2) * SECTORS_PER_CLUSTER
        count = nclusters * SECTORS_PER_CLUSTER
        out.append((lba, count))
    return out


def crc_sections(fat):
    sections = [
        ("head", 0, 2048),
        ("fat", FAT_START, FAT_SECTORS),
        ("left", WINDOW_START - MARGIN, MARGIN),
        ("right", WINDOW_START + WINDOW_COUNT, MARGIN),
        ("window", WINDOW_START, WINDOW_COUNT),
    ]
    for lba, count in allocated_sector_runs(fat):
        sections.append(("alloc", lba, count))
    return sections


def take_crc_entries(device, sections, log=log, label="crc"):
    entries = []
    total = sum(c for _, _, c in sections)
    done = 0
    t0 = time.time()
    tick = t0
    for name, start, count in sections:
        at = start
        end = start + count
        while at < end:
            chunk = min(65536, end - at)
            for s, n, crc, _ in device.stream(at, chunk, False):
                entries.append(
                    {"label": name, "start": s, "count": n, "crc": crc}
                )
            at += chunk
            done += chunk
            if time.time() - tick > 30:
                tick = time.time()
                rate = done * 512 / max(1e-9, tick - t0)
                log(
                    "%s %.1f%% %.2f MB/s eta %.1f min",
                    label,
                    100.0 * done / max(1, total),
                    rate / 1e6,
                    (total - done) * 512 / max(1.0, rate) / 60,
                )
    log("%s complete: %d frames, %d sectors", label, len(entries), total)
    return entries


def compare_crc_entries(before, after):
    mismatches = []
    if len(before) != len(after):
        mismatches.append(("length", len(before), len(after)))
    for i, (a, b) in enumerate(zip(before, after)):
        if a != b:
            mismatches.append((i, a, b))
            if len(mismatches) >= 20:
                break
    return mismatches


def scan_crcs(device, sectors, log=log, label="scan"):
    crcs = []
    at = 0
    t0 = time.time()
    tick = t0
    while at < sectors:
        count = min(65536, sectors - at)
        for s, n, crc, _ in device.stream(at, count, False):
            if n != BLOCK_SECTORS:
                raise ProtocolError(f"unexpected CRC frame size {n} at {s}")
            crcs.append(crc)
        at += count
        if time.time() - tick > 60:
            tick = time.time()
            rate = at * 512 / max(1e-9, tick - t0)
            log(
                "%s %.1f%% %.2f MB/s eta %.1f min",
                label,
                100.0 * at / sectors,
                rate / 1e6,
                (sectors - at) * 512 / max(1.0, rate) / 60,
            )
    if len(crcs) != sectors // BLOCK_SECTORS:
        raise ProtocolError("CRC scan returned the wrong number of blocks")
    log("%s complete: %d blocks", label, len(crcs))
    return crcs


def save_live(device, work, sectors, label, log=log):
    free = shutil.disk_usage(work).free
    needed = sectors * 512 + 4 * (sectors // BLOCK_SECTORS) + (64 << 20)
    if free < needed:
        raise RuntimeError(
            f"only {free} bytes free in {work}; need {needed} for the live image"
        )
    ts = time.strftime("%Y%m%d-%H%M%S")
    image_path = os.path.join(work, f"{label}-{ts}.img")
    crc_path = os.path.join(work, f"{label}-{ts}.crc32")
    tmp_img = image_path + ".part"
    tmp_crc = crc_path + ".part"
    fd_img = os.open(tmp_img, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    fd_crc = os.open(tmp_crc, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    f_img = os.fdopen(fd_img, "wb")
    f_crc = os.fdopen(fd_crc, "wb")
    h = hashlib.sha256()
    at = 0
    t0 = time.time()
    tick = t0
    try:
        while at < sectors:
            count = min(65536, sectors - at)
            for s, n, crc, out in device.stream(at, count, True):
                f_img.write(out)
                h.update(out)
                f_crc.write(struct.pack("<I", crc))
            at += count
            if time.time() - tick > 60:
                tick = time.time()
                rate = at * 512 / max(1e-9, tick - t0)
                log(
                    "save %.1f%% %.2f MB/s eta %.1f min",
                    100.0 * at / sectors,
                    rate / 1e6,
                    (sectors - at) * 512 / max(1.0, rate) / 60,
                )
        f_img.flush()
        os.fsync(f_img.fileno())
        f_crc.flush()
        os.fsync(f_crc.fileno())
    finally:
        f_img.close()
        f_crc.close()
    os.chmod(tmp_img, 0o600)
    os.chmod(tmp_crc, 0o600)
    os.replace(tmp_img, image_path)
    os.replace(tmp_crc, crc_path)
    digest = h.hexdigest()
    log("saved live image %s (%d bytes, sha256 %s)", image_path, sectors * 512, digest)
    return image_path, crc_path, digest


def diff_blocks(live_crcs, target_crcs):
    if len(live_crcs) != len(target_crcs):
        raise ValueError("CRC lists have different lengths")
    return [i for i, (a, b) in enumerate(zip(live_crcs, target_crcs)) if a != b]


def ranges_from_blocks(blocks):
    if not blocks:
        return []
    out = []
    start = prev = blocks[0]
    for b in blocks[1:]:
        if b == prev + 1:
            prev = b
        else:
            out.append((start, prev - start + 1))
            start = prev = b
    out.append((start, prev - start + 1))
    return out


def arm_write(device, start, count, data, log=log, what=""):
    wait_ms, recovered = device.write_block(start, count, data)
    log(
        "write %s LBA %d x%d: ok, ready wait %d ms%s",
        what,
        start,
        count,
        wait_ms,
        ", recovered after timeout re-open" if recovered else "",
    )
    if recovered:
        device.arm()
        log("re-armed after timeout recovery")
    return recovered


def run_restore_writes(device, image_path, diffs, log=log, on_block=None):
    ordered = [b for b in sorted(diffs) if b != 0]
    with open(image_path, "rb") as image:
        for block in ordered:
            image.seek(block * BLOCK_BYTES)
            data = image.read(BLOCK_BYTES)
            if len(data) != BLOCK_BYTES:
                raise RuntimeError("short target image read")
            arm_write(
                device,
                block * BLOCK_SECTORS,
                BLOCK_SECTORS,
                data,
                log,
                f"block {block}",
            )
            if on_block:
                on_block(block)
        if 0 in diffs:
            image.seek(0)
            target0 = image.read(BLOCK_BYTES)
            if len(target0) != BLOCK_BYTES:
                raise RuntimeError("short target block 0 read")
            live0 = device.read_block(0, BLOCK_SECTORS)
            runs = []
            sector = 1
            while sector < BLOCK_SECTORS:
                if live0[sector * 512 : (sector + 1) * 512] == target0[
                    sector * 512 : (sector + 1) * 512
                ]:
                    sector += 1
                    continue
                start = sector
                while sector < BLOCK_SECTORS and live0[
                    sector * 512 : (sector + 1) * 512
                ] != target0[sector * 512 : (sector + 1) * 512]:
                    sector += 1
                runs.append((start, sector - start))
            for start, length in runs:
                arm_write(
                    device,
                    start,
                    length,
                    target0[start * 512 : (start + length) * 512],
                    log,
                    f"block 0 sectors {start}..{start + length - 1}",
                )
            if live0[0:512] != target0[0:512]:
                arm_write(device, 0, 1, target0[0:512], log, "MBR (sector 0) last")
            if on_block:
                on_block(0)


def load_state(path):
    with open(path, "r", encoding="utf-8") as f:
        return json.load(f)


def make_pattern(lba, count, original):
    out = bytearray()
    for i in range(count):
        sector = lba + i
        block = bytearray(
            hashlib.shake_256(b"C606-write-test" + struct.pack("<I", sector)).digest(512)
        )
        block[0:4] = struct.pack("<I", sector)
        orig = original[i * 512 : (i + 1) * 512]
        if bytes(block) == orig:
            block[-1] ^= 0xFF
        out.extend(block)
    return bytes(out)


def write_test_window_steps(device, original, log):
    def readback_one(label):
        got = device.read_block(WINDOW_START, 8)[:512]
        if got != expected_one:
            raise RuntimeError(f"{label}: readback differs")
        log("%s: readback matches", label)

    expected_one = original[:512]
    log("step 1: write the existing bytes to one sector (CMD24)")
    arm_write(device, WINDOW_START, 1, expected_one, log, "step 1")
    readback_one("step 1")

    pattern_one = make_pattern(WINDOW_START, 1, original)
    log("step 2: write a unique pattern to one sector (CMD24)")
    arm_write(device, WINDOW_START, 1, pattern_one, log, "step 2")
    expected_one = pattern_one
    readback_one("step 2")

    pattern_all = make_pattern(WINDOW_START, WINDOW_COUNT, original)
    log("step 3: write unique patterns to all 64 sectors (CMD25)")
    arm_write(device, WINDOW_START, WINDOW_COUNT, pattern_all, log, "step 3")
    got = device.read_block(WINDOW_START, WINDOW_COUNT)
    if got != pattern_all:
        raise RuntimeError("step 3: 64-sector readback differs")
    log("step 3: 64-sector readback matches")

    log("step 4: re-open the card and read the pattern again")
    device.reopen()
    got = device.read_block(WINDOW_START, WINDOW_COUNT)
    if got != pattern_all:
        raise RuntimeError("step 4: readback after re-open differs")
    log("step 4: readback after CMD0/identification matches")

    log("step 5: write the saved original bytes back")
    device.arm()
    arm_write(device, WINDOW_START, WINDOW_COUNT, original, log, "step 5")
    device.reopen()
    got = device.read_block(WINDOW_START, WINDOW_COUNT)
    if got != original:
        raise RuntimeError("step 5: original bytes did not read back")
    log("step 5: saved original bytes restored and verified")


def recover_window(device, original, log):
    try:
        try:
            device.reopen()
        except Exception:
            device.recover()
        got = device.read_block(WINDOW_START, WINDOW_COUNT)
        if got == original:
            log("recovery: window already matches the saved bytes")
            return True
        log("recovery: window differs; trying once to write the saved bytes back")
        device.arm()
        device.write_block(WINDOW_START, WINDOW_COUNT, original)
        try:
            device.reopen()
        except Exception:
            device.recover()
        got = device.read_block(WINDOW_START, WINDOW_COUNT)
        if got == original:
            log("recovery: saved bytes written back and verified")
            return True
        log("recovery: saved bytes did NOT verify after the one write attempt")
        return False
    except Exception as e:
        log("recovery failed: %r", e)
        return False


def cmd_probe(args):
    backup = args.backup_dir or DEFAULT_BACKUP
    identity = load_identity(backup)
    image = args.image or os.path.join(HERE, "writer-test.bin")
    port = resolve_port(args.port)
    dev = None
    try:
        dev = Writer(image, identity=identity, port=port)
        st, sectors, regs, ext = dev.info()
        log(
            "probe: image=%s status=%d sectors=%d cache_ctrl=%d partition_config=%d boot_mult=%d gp=%s",
            os.path.basename(image),
            st,
            sectors,
            ext[33],
            ext[179],
            ext[226],
            ext[143:155].hex(),
        )
        if st or sectors != SECTORS:
            raise RuntimeError("card identity/geometry mismatch")
        first = dev.read_block(0, 64)
        second = dev.read_block(0, 64)
        if first != second:
            raise RuntimeError("sector 0..63 did not read the same twice")
        crcs = [crc for _, _, crc, _ in dev.stream(0, 2048, False)]
        if (zlib.crc32(first) & 0xFFFFFFFF) != crcs[0]:
            raise RuntimeError("sector 0..63 data and CRC-only pass disagree")
        digest = hashlib.sha256(struct.pack("<%dI" % len(crcs), *crcs)).hexdigest()
        log(
            "probe: sectors 0..63 stable, FAT signature=%s, first 64-sector crc=%08x, crc(0..2047) set sha256=%s",
            first[510:512].hex(),
            crcs[0],
            digest,
        )
        return 0
    finally:
        if dev:
            if args.no_reboot:
                dev.close()
                log("left in download mode without reboot (--no-reboot)")
            else:
                try:
                    dev.reset()
                    log("reboot into installed firmware")
                except Exception as e:
                    log("reset failed: %r", e)


def cmd_plan(args):
    backup = args.backup_dir or DEFAULT_BACKUP
    image = os.path.join(backup, "emmc.img")
    crc_path = os.path.join(backup, "emmc.crc32")
    verify_backup_image(image)
    target_crcs = load_crc_file(crc_path)
    identity = load_identity(backup)
    port = resolve_port(args.port)
    dev = None
    try:
        dev = Writer(os.path.join(HERE, "writer-test.bin"), identity=identity, port=port)
        check_live_card(dev)
        live = scan_crcs(dev, SECTORS, label="plan")
        diffs = diff_blocks(live, target_crcs)
        log("%d of %d 32 KiB blocks differ", len(diffs), TOTAL_BLOCKS)
        for start, length in ranges_from_blocks(diffs):
            log(
                "blocks %d..%d: LBAs %d..%d",
                start,
                start + length - 1,
                start * BLOCK_SECTORS,
                (start + length) * BLOCK_SECTORS - 1,
            )
        return 0
    finally:
        if dev:
            try:
                dev.reset()
                log("reboot into installed firmware")
            except Exception as e:
                log("reset failed: %r", e)


def cmd_test(args):
    if args.check and args.confirm:
        raise SystemExit("--check and --confirm are mutually exclusive")
    backup = args.backup_dir or DEFAULT_BACKUP
    image = os.path.join(backup, "emmc.img")
    crc_path = os.path.join(backup, "emmc.crc32")
    work = ensure_workdir(args.work_dir or DEFAULT_WORK)
    ts = time.strftime("%Y%m%d-%H%M%S")
    log = make_file_logger(os.path.join(work, f"test-log-{ts}.log"))
    verify_backup_image(image, log)
    target_crcs = load_crc_file(crc_path)  # validates the backup crc file
    del target_crcs
    identity = load_identity(backup)
    port = resolve_port(args.port)
    dev = None
    result = 1
    try:
        log(
            "test window LBA %d..%d (%d sectors)",
            WINDOW_START,
            WINDOW_START + WINDOW_COUNT - 1,
            WINDOW_COUNT,
        )
        dev = Writer(
            os.path.join(HERE, "writer-test.bin"), identity=identity, port=port
        )
        check_live_card(dev, log)

        log("check 2: MBR and FAT32 boot sector against emmc.img")
        live0 = dev.read_block(0, 64)
        image0 = read_image_range(image, 0, 64 * 512)
        check_mbr_and_fat_boot(live0, image0)
        log("check 2: MBR and FAT32 boot sector match")

        log("check 3: read the whole live FAT and test the 32 MiB margin")
        fat = dev.read_block(FAT_START, FAT_SECTORS)
        c0, c1 = check_fat_margin_free(fat)
        log("check 3: clusters %d..%d are free", c0, c1)

        log("check 4: read the test window twice")
        w1 = dev.read_block(WINDOW_START, WINDOW_COUNT)
        w2 = dev.read_block(WINDOW_START, WINDOW_COUNT)
        if w1 != w2:
            raise PreflightError("test window read twice differs")
        original_path = os.path.join(work, f"test-original-{ts}.bin")
        atomic_write_bytes(original_path, w1, 0o600)
        log("check 4: window bytes saved (fsynced) to %s", original_path)
        if w1 != b"\x00" * len(w1):
            log(
                "WARNING: test window is not all zero (%d nonzero bytes); tell the owner before writing",
                len(w1) - w1.count(0),
            )
            if not args.allow_nonzero_original:
                if args.check:
                    log("check mode: stopping here; no writes made")
                    result = 0
                    return result
                raise PreflightError(
                    "window is not all zero; rerun with --allow-nonzero-original after telling the owner"
                )
        else:
            log("check 4: window is all zero and stable")

        if args.check:
            log("all quick preflight checks passed; no writes made")
            result = 0
            return result

        log("check 5: take the before CRCs")
        sections = crc_sections(fat)
        before = take_crc_entries(dev, sections, log, "before")
        before_path = os.path.join(work, f"test-before-{ts}.json")
        atomic_write_json(
            before_path,
            {"window": [WINDOW_START, WINDOW_COUNT], "entries": before},
        )
        log("check 5: before CRCs saved to %s", before_path)
        if not args.confirm:
            log("checks passed; no writes made. Run again with --confirm after approval.")
            result = 0
            return result

        log("arming writer-test.bin for its hard-coded window")
        dev.arm()
        step_ok = True
        try:
            write_test_window_steps(dev, w1, log)
        except Exception as e:
            step_ok = False
            log("WRITE STEP FAILED: %r", e)
            recovered = recover_window(dev, w1, log)
        else:
            recovered = True

        if step_ok or recovered:
            log("step 6: take the before CRCs again")
            after = take_crc_entries(dev, sections, log, "after")
            after_path = os.path.join(work, f"test-after-{ts}.json")
            atomic_write_json(
                after_path,
                {"window": [WINDOW_START, WINDOW_COUNT], "entries": after},
            )
            mismatches = compare_crc_entries(before, after)
            if mismatches:
                log("step 6: CRC MISMATCHES: %r", mismatches[:5])
                result = 1
            else:
                log("step 6: all before CRCs match after (%d frames)", len(before))
                result = 0 if step_ok else 1
        else:
            log("step 6 skipped: window recovery failed")
            result = 1

        log("step 7: reboot with op 4; ask the owner to confirm stock starts normally")
        return result
    except PreflightError as e:
        log("PREFLIGHT STOP: %s", e)
        result = 2
        return result
    except Exception as e:
        log("ERROR: %r", e)
        result = 1
        return result
    finally:
        if dev:
            try:
                dev.reset()
                log("reboot into installed firmware (op 4)")
            except Exception as e:
                log("reset failed: %r", e)


def cmd_restore(args):
    backup = args.backup_dir or DEFAULT_BACKUP
    image = os.path.join(backup, "emmc.img")
    crc_path = os.path.join(backup, "emmc.crc32")
    work = ensure_workdir(args.work_dir or DEFAULT_WORK)
    state_path = os.path.join(work, "restore-state.json")
    verify_backup_image(image)
    target_crcs = load_crc_file(crc_path)
    identity = load_identity(backup)

    state = None
    if args.resume:
        if not os.path.exists(state_path):
            raise SystemExit("--resume: no restore-state.json in work dir")
        state = load_state(state_path)
        if state.get("target_sha256") != IMAGE_SHA256 or state.get("sectors") != SECTORS:
            raise SystemExit("--resume: state does not match this backup image")
        if state.get("status") == "done":
            log("restore already marked done in %s", state_path)
            return 0
    try:
        answer = input(
            "Type RESTORE to write emmc.img back to this C606 "
            "(differing blocks only; sector 0 last): "
        )
    except EOFError:
        answer = ""
    if answer.strip() != "RESTORE":
        log("restore aborted; nothing written")
        return 2

    port = resolve_port(args.port)
    dev = None
    result = 1
    try:
        dev = Writer(os.path.join(HERE, "writer-full.bin"), identity=identity, port=port)
        check_live_card(dev)
        if not args.resume:
            if os.path.exists(state_path):
                old = f"{state_path}.old-{time.strftime('%Y%m%d-%H%M%S')}"
                os.replace(state_path, old)
                log("previous restore state kept as %s", old)
            if args.no_save:
                log("--no-save: scanning current card CRCs without saving an image")
                live_crcs = scan_crcs(dev, SECTORS, label="live")
                live_image = None
                live_crc_path = None
                live_sha = None
            else:
                live_image, live_crc_path, live_sha = save_live(
                    dev, work, SECTORS, "live"
                )
                live_crcs = load_crc_file(live_crc_path)
            diffs = diff_blocks(live_crcs, target_crcs)
            state = {
                "version": 1,
                "target_image": image,
                "target_sha256": IMAGE_SHA256,
                "sectors": SECTORS,
                "block_sectors": BLOCK_SECTORS,
                "blocks": TOTAL_BLOCKS,
                "live_image": live_image,
                "live_crc32": live_crc_path,
                "live_sha256": live_sha,
                "started_at": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
                "status": "writing",
                "diffs_total": len(diffs),
                "written": 0,
                "last_block": None,
            }
            atomic_write_json(state_path, state)
        else:
            log("--resume: re-scanning the current card to find remaining blocks")
            live_crcs = scan_crcs(dev, SECTORS, label="resume")
            diffs = diff_blocks(live_crcs, target_crcs)
            state["status"] = "writing"
            state["resumed"] = state.get("resumed", 0) + 1
            state["diffs_remaining"] = len(diffs)
            atomic_write_json(state_path, state)

        log("%d differing 32 KiB blocks", len(diffs))
        for start, length in ranges_from_blocks(diffs):
            log(
                "  blocks %d..%d (LBAs %d..%d)",
                start,
                start + length - 1,
                start * BLOCK_SECTORS,
                (start + length) * BLOCK_SECTORS - 1,
            )
        if not diffs:
            log("card already matches emmc.img; no writes needed")
        else:
            dev.arm()
            log("armed writer-full.bin for the whole card")
            last_save = [0.0]
            done = [0]

            def on_block(block):
                done[0] += 1
                state["written"] = state.get("written", 0) + 1
                state["last_block"] = block
                now = time.time()
                if now - last_save[0] > 5:
                    last_save[0] = now
                    atomic_write_json(state_path, state)
                    log(
                        "restore progress: %d/%d differing blocks",
                        done[0],
                        state["diffs_total"],
                    )

            try:
                run_restore_writes(dev, image, diffs, log, on_block)
            except Exception:
                state["status"] = "interrupted"
                state["error_at"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
                atomic_write_json(state_path, state)
                raise

        log("final full CRC pass")
        final_crcs = scan_crcs(dev, SECTORS, label="final")
        bad = diff_blocks(final_crcs, target_crcs)
        state["final_crc_mismatches"] = len(bad)
        if bad:
            state["status"] = "failed"
            atomic_write_json(state_path, state)
            log("FINAL CRC PASS FAILED: %d blocks differ, first %r", len(bad), bad[:10])
            result = 1
        else:
            state["status"] = "done"
            state["finished_at"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
            atomic_write_json(state_path, state)
            log("restore complete: full CRC pass matches emmc.crc32")
            result = 0
        log("reboot with op 4 and check rides, maps and settings")
        return result
    except Exception as e:
        log("ERROR: %r", e)
        return 1
    finally:
        if dev:
            try:
                dev.reset()
                log("reboot into installed firmware (op 4)")
            except Exception as e:
                log("reset failed: %r", e)


def cmd_selftest(args):
    ok = True
    cc = os.environ.get("CC", "cc")
    with tempfile.TemporaryDirectory(prefix="c606-gate-") as td:
        for name, extra in (("test", ["-DTEST_IMAGE"]), ("full", [])):
            out = os.path.join(td, f"gate_test_{name}")
            cmd = [
                cc,
                "-std=c99",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-O2",
                "-I",
                HERE,
                *extra,
                os.path.join(HERE, "tests", "gate_test.c"),
                "-o",
                out,
            ]
            r = subprocess.run(cmd)
            ok = ok and r.returncode == 0
            if r.returncode == 0:
                r = subprocess.run([out])
                ok = ok and r.returncode == 0
    r = subprocess.run(
        [sys.executable, os.path.join(HERE, "tests", "test_host.py")]
    )
    ok = ok and r.returncode == 0
    if not ok:
        raise SystemExit(1)
    log("selftest passed")
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)

    p = sub.add_parser("selftest")
    p.set_defaults(func=cmd_selftest)

    for name, func in (("probe", cmd_probe), ("plan", cmd_plan)):
        p = sub.add_parser(name)
        p.add_argument("--port")
        p.add_argument("--backup-dir")
        p.set_defaults(func=func)
        if name == "probe":
            p.add_argument("--image")
            p.add_argument("--no-reboot", action="store_true")

    p = sub.add_parser("test")
    p.add_argument("--port")
    p.add_argument("--backup-dir")
    p.add_argument("--work-dir")
    p.add_argument("--check", action="store_true")
    p.add_argument("--confirm", action="store_true")
    p.add_argument("--allow-nonzero-original", action="store_true")
    p.set_defaults(func=cmd_test)

    p = sub.add_parser("restore")
    p.add_argument("--port")
    p.add_argument("--backup-dir")
    p.add_argument("--work-dir")
    p.add_argument("--no-save", action="store_true")
    p.add_argument("--resume", action="store_true")
    p.set_defaults(func=cmd_restore)

    args = parser.parse_args()
    rc = args.func(args)
    sys.exit(rc if isinstance(rc, int) else 0)


if __name__ == "__main__":
    main()
