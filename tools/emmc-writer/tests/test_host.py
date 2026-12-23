#!/usr/bin/env python3
"""Offline host-side tests for emmc_write.py using a fake device."""
import os
import struct
import sys
import tempfile
import unittest
import zlib

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import emmc_write as ew


def make_frame(status=0, sector=0, count=0, mask=0, crc=0):
    h = [0x50523643, status, sector, count, mask, crc, 0]
    h[6] = zlib.crc32(struct.pack("<6I", *h[:6])) & 0xFFFFFFFF
    return struct.pack("<7I", *h)


def block_crcs(data, block_sectors=64):
    size = block_sectors * 512
    return [
        zlib.crc32(data[i : i + size]) & 0xFFFFFFFF
        for i in range(0, len(data), size)
    ]


class BufferPort:
    def __init__(self, incoming=b""):
        self.incoming = bytearray(incoming)
        self.outgoing = bytearray()
        self.timeout = 0
        self.write_timeout = 0

    def read(self, n):
        data = bytes(self.incoming[:n])
        del self.incoming[:n]
        return data

    def write(self, data):
        self.outgoing.extend(data)

    def reset_input_buffer(self):
        self.incoming.clear()

    def close(self):
        pass


class FakeDevice:
    def __init__(self, sectors, data, ext=None, fail_on_write_at=None):
        if data is not None and len(data) != sectors * 512:
            raise ValueError("fake device size")
        self.sectors = sectors
        self.mem = None if data is None else bytearray(data)
        self.ext = bytearray(ext if ext is not None else bytes(512))
        if ext is None:
            self.ext[33] = 0
            self.ext[179] = 0
            self.ext[226] = 16
        self.armed = False
        self.writes = []
        self.write_calls = 0
        self.fail_on_write_at = fail_on_write_at
        self.reopen_count = 0
        self.reset_count = 0

    def info(self):
        return 0, self.sectors, b"\x00" * 36, bytes(self.ext)

    def stream(self, start, count, data):
        if count <= 0 or count % 8 or start < 0 or start + count > self.sectors:
            raise ew.ProtocolError("bad fake stream range")
        at = start
        end = start + count
        while at < end:
            n = min(64, end - at)
            raw = bytes(self.mem[at * 512 : (at + n) * 512])
            out = raw if data else b""
            yield at, n, zlib.crc32(raw) & 0xFFFFFFFF, out
            at += n

    def read_block(self, start, count):
        return b"".join(out for _, _, _, out in self.stream(start, count, True))

    def arm(self):
        self.armed = True

    def write_block(self, start, count, data):
        if not self.armed:
            raise ew.DeviceError(6, "fake device not armed")
        if count < 1 or count > 64 or len(data) != count * 512:
            raise ValueError("bad fake write")
        self.write_calls += 1
        if self.fail_on_write_at == self.write_calls:
            self.armed = False
            raise ew.DeviceError(3, "injected mid-run data error")
        self.writes.append((start, count, bytes(data)))
        self.mem[start * 512 : (start + count) * 512] = data
        return 7, False

    def reopen(self):
        self.armed = False
        self.reopen_count += 1

    def reset(self):
        self.reset_count += 1


class ProtocolTests(unittest.TestCase):
    def test_request_encoding(self):
        r = ew.encode_request(8, 5570560, 64)
        self.assertEqual(len(r), 20)
        self.assertEqual(r[:4], b"C6RQ")
        q = struct.pack("<III", 8, 5570560, 64)
        self.assertEqual(r[4:16], q)
        self.assertEqual(struct.unpack("<I", r[16:20])[0], zlib.crc32(q) & 0xFFFFFFFF)

    def test_frame_parsing_and_crc_failures(self):
        good = make_frame(0, 12, 34, 56, 78)
        self.assertEqual(ew.parse_frame(good), (0, 12, 34, 56, 78))
        with self.assertRaises(ew.ProtocolError):
            ew.parse_frame(good[:27])
        bad_magic = b"XXXX" + good[4:]
        with self.assertRaises(ew.ProtocolError):
            ew.parse_frame(bad_magic)
        bad_crc = good[:24] + struct.pack("<I", 0xDEADBEEF)
        with self.assertRaises(ew.ProtocolError):
            ew.parse_frame(bad_crc)

    def test_writer_frame_uses_ports(self):
        w = ew.Writer.__new__(ew.Writer)
        w.p = BufferPort(make_frame(0, 1, 2, 3, 4))
        self.assertEqual(w.frame(), (0, 1, 2, 3, 4))
        w.p = BufferPort(make_frame(0, 1, 2, 3, 4)[:24] + b"\x00\x00\x00\x00")
        with self.assertRaises(ew.ProtocolError):
            w.frame()

    def test_write_block_checks_payload_reply_crc_and_reports_mask(self):
        data = bytes(range(256)) * 2
        good_crc = zlib.crc32(data) & 0xFFFFFFFF
        frames = make_frame(0, 100, 1, 0) + make_frame(0, 100, 1, 0x80000012, good_crc)
        w = ew.Writer.__new__(ew.Writer)
        w.p = BufferPort(frames)
        ms, recovered = w.write_block(100, 1, data)
        self.assertEqual((ms, recovered), (18, True))
        self.assertEqual(
            bytes(w.p.outgoing[-516:]), data + struct.pack("<I", good_crc)
        )

        frames = make_frame(0, 100, 1, 0) + make_frame(0, 100, 1, 0, good_crc ^ 1)
        w = ew.Writer.__new__(ew.Writer)
        w.p = BufferPort(frames)
        with self.assertRaises(ew.ProtocolError):
            w.write_block(100, 1, data)

        w = ew.Writer.__new__(ew.Writer)
        w.p = BufferPort(make_frame(8, 100, 1, 0, 0))
        with self.assertRaises(ew.DeviceError) as ctx:
            w.write_block(100, 1, data)
        self.assertEqual(ctx.exception.status, 8)

    def test_arm_uses_two_requests(self):
        w = ew.Writer.__new__(ew.Writer)
        w.p = BufferPort(make_frame(0, 0x12345678, 0, 0, 0) + make_frame(0))
        w.arm()
        out = bytes(w.p.outgoing)
        self.assertEqual(len(out), 40)
        self.assertEqual(out[:4], b"C6RQ")
        self.assertEqual(struct.unpack_from("<I", out, 4)[0], 6)
        self.assertEqual(struct.unpack_from("<I", out, 24)[0], 7)
        self.assertEqual(struct.unpack_from("<I", out, 28)[0], 0x12345678)

    def test_card_geometry_gate(self):
        dev = FakeDevice(ew.SECTORS, None)
        ew.check_live_card(dev, lambda *a: None)
        bad = FakeDevice(ew.SECTORS, None)
        bad.ext[33] = 1
        with self.assertRaises(ew.PreflightError):
            ew.check_live_card(bad, lambda *a: None)
        bad = FakeDevice(ew.SECTORS - 1, None)
        with self.assertRaises(ew.PreflightError):
            ew.check_live_card(bad, lambda *a: None)


class RestoreTests(unittest.TestCase):
    def test_diff_and_ranges(self):
        self.assertEqual(ew.diff_blocks([1, 2, 3], [1, 9, 3]), [1])
        self.assertEqual(ew.ranges_from_blocks([]), [])
        self.assertEqual(ew.ranges_from_blocks([1, 2, 3, 9, 10]), [(1, 3), (9, 2)])

    def test_restore_writes_zero_blocks_and_writes_mbr_last(self):
        sectors = 256
        target = bytearray(bytes([0xAA]) * (sectors * 512))
        target[64 * 512 : 128 * 512] = bytes(64 * 512)  # block 1 is all zero
        target[2 * 512 : 3 * 512] = bytes([0x22]) * 512  # block 0, sector 2
        target[0:512] = bytes([0x11]) * 512  # MBR
        live = bytearray(target)
        live[0:192 * 512] = bytes([0x55]) * (192 * 512)
        with tempfile.TemporaryDirectory() as td:
            path = os.path.join(td, "target.img")
            with open(path, "wb") as f:
                f.write(target)
            dev = FakeDevice(sectors, live)
            dev.arm()
            target_crcs = block_crcs(target)
            live_crcs = block_crcs(live)
            diffs = ew.diff_blocks(live_crcs, target_crcs)
            self.assertIn(0, diffs)
            self.assertIn(1, diffs)
            ew.run_restore_writes(dev, path, diffs, log=lambda *a: None)
            self.assertEqual(bytes(dev.mem), bytes(target))
            zero_writes = [
                w for w in dev.writes if w[0] == 64 and w[1] == 64
            ]
            self.assertEqual(len(zero_writes), 1)
            self.assertEqual(zero_writes[0][2], bytes(64 * 512))
            # No write touched block 3 (already matching).
            self.assertFalse(any(w[0] >= 192 for w in dev.writes))
            # MBR sector 0 is the very last write.
            self.assertEqual(dev.writes[-1][0:2], (0, 1))
            self.assertEqual(dev.writes[-1][2], target[0:512])

    def test_restore_resumes_after_midrun_device_error(self):
        sectors = 512
        target = bytes([(i * 7) & 0xFF for i in range(sectors * 512)])
        live = bytes([(i * 3 + 1) & 0xFF for i in range(sectors * 512)])
        with tempfile.TemporaryDirectory() as td:
            path = os.path.join(td, "target.img")
            with open(path, "wb") as f:
                f.write(target)
            target_crcs = block_crcs(target)
            dev = FakeDevice(sectors, live, fail_on_write_at=2)
            dev.arm()
            diffs = ew.diff_blocks(block_crcs(live), target_crcs)
            with self.assertRaises(ew.DeviceError):
                ew.run_restore_writes(dev, path, diffs, log=lambda *a: None)
            self.assertEqual(len(dev.writes), 1)
            self.assertFalse(dev.armed)
            # Resume from the current bytes as a fresh session would.
            resumed = FakeDevice(sectors, bytes(dev.mem))
            resumed.arm()
            current_crcs = block_crcs(bytes(resumed.mem))
            remaining = ew.diff_blocks(current_crcs, target_crcs)
            self.assertEqual(len(remaining), len(diffs) - 1)
            ew.run_restore_writes(resumed, path, remaining, log=lambda *a: None)
            self.assertEqual(bytes(resumed.mem), target)
            # Block 1 was already written before the injected failure; resume
            # must not rewrite it.
            self.assertNotIn(1, [w[0] // 64 for w in resumed.writes])

    def test_save_live_writes_every_block_and_crc_file(self):
        sectors = 256
        data = bytes([0x00, 0x11] * (sectors * 256))
        dev = FakeDevice(sectors, data)
        with tempfile.TemporaryDirectory() as td:
            image, crc_path, digest = ew.save_live(
                dev, td, sectors, "live", log=lambda *a: None
            )
            with open(image, "rb") as f:
                self.assertEqual(f.read(), data)
            with open(crc_path, "rb") as f:
                crcs = [v[0] for v in struct.iter_unpack("<I", f.read())]
            self.assertEqual(crcs, block_crcs(data))
            self.assertEqual(digest, __import__("hashlib").sha256(data).hexdigest())


if __name__ == "__main__":
    unittest.main(verbosity=2)
