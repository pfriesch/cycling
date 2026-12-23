"""Host side of the read-only C606 eMMC reader.  probe | dump DIR | verify DIR | reset
The reader lives in RAM only; `reset` (also run at the end) reboots the installed firmware."""
import fcntl, hashlib, json, os, struct, sys, time, zlib
import esptool
from esptool.cmds import attach_flash, detect_chip, load_ram
HERE = os.path.dirname(os.path.abspath(__file__))
PORT = os.environ.get("C606_PORT", "/dev/cu.usbmodem14501")
LOCK = os.path.expanduser("~/projects/magene-oss/.local/usb.lock")
CH = 64 * 512
def log(*a): print(time.strftime("%H:%M:%S"), *a, flush=True)
class Lost(Exception): pass
class Reader:
    def __init__(self, identity=None, flash_to=None):
        self.lock = open(LOCK, "a"); fcntl.flock(self.lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        esp = detect_chip(PORT, connect_mode="default-reset")
        assert esp.CHIP_NAME == "ESP32-S3" and not esp.IS_STUB
        mac = ":".join("%02x" % b for b in esp.read_mac())
        if identity and mac != identity.lower(): esp.watchdog_reset(); raise SystemExit("not the backed-up C606")
        if flash_to:  # same moment as the card copy: the next connect is a USB reset straight back into download mode
            stub = esp.run_stub(); attach_flash(stub)
            data = stub.read_flash(0, 1 << 24)
            assert len(data) == 1 << 24 and stub.flash_md5sum(0, 1 << 24) == hashlib.md5(data).hexdigest()
            fd = os.open(flash_to, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600); os.write(fd, data); os.close(fd)
            log("flash re-read and matched by device MD5", hashlib.sha256(data).hexdigest())
            stub._port.close(); esp = detect_chip(PORT, connect_mode="default-reset"); assert not esp.IS_STUB
        load_ram(esp, HERE + "/reader.bin")
        self.p = esp._port; self.p.timeout = 5; self.p.write_timeout = 5
        time.sleep(1.8); self.p.reset_input_buffer()
    def req(self, op, a=0, b=0):
        q = struct.pack("<III", op, a, b)
        self.p.write(b"C6RQ" + q + struct.pack("<I", zlib.crc32(q)))
    def get(self, n):
        d = self.p.read(n)
        if len(d) != n: raise Lost("short read %d/%d" % (len(d), n))
        return d
    def frame(self):
        h = self.get(28); w = struct.unpack("<7I", h)
        if h[:4] != b"C6RP" or zlib.crc32(h[:24]) != w[6]: raise Lost("bad frame")
        return w[1:6]
    def info(self):
        self.req(1); st, sec, _, _, crc = self.frame(); regs = self.get(36); ext = self.get(512)
        if zlib.crc32(ext) != crc: raise Lost("ext_csd crc")
        return st, sec, regs, ext
    def recover(self):
        time.sleep(6); self.p.reset_input_buffer(); self.req(5); log("card re-open", self.frame()[:2])
    def stream(self, start, count, data):
        self.req(2 if data else 3, start, count); at = start
        while at < start + count:
            st, sec, n, mask, crc = self.frame()
            if st or sec != at: raise Lost("reader status %d at %d" % (st, sec))
            out = b""
            if data:
                out = b"".join(self.get(1) * 4096 if mask >> i & 1 else self.get(4096) for i in range(n // 8))
                if zlib.crc32(out) != crc: raise Lost("payload crc at %d" % at)
            yield at, n, crc, out; at += n
    def reset(self):
        self.req(4); log("reboot into installed firmware", self.frame()[0]); self.p.close()
def run(r, op, d, sectors):
    img, crcs = d + "/emmc.img", d + "/emmc.crc32"
    if op == "dump":
        f = open(img, "r+b" if os.path.exists(img) else "w+b"); os.chmod(img, 0o600); f.truncate(sectors * 512)
        c = open(crcs, "r+b" if os.path.exists(crcs) else "w+b"); os.chmod(crcs, 0o600)
        at = (c.seek(0, 2) // 4) * 64; c.seek(at // 64 * 4)
    else:
        c = open(crcs, "rb").read(); f = open(img, "rb"); at = 0; bad = []
    t = time.time(); t0 = at; tick = t; fails = 0
    while at < sectors:
        try:
            for s, n, crc, out in r.stream(at, min(65536, sectors - at), op == "dump"):
                if op == "dump":
                    if out.count(0) != len(out): f.seek(s * 512); f.write(out)
                    c.write(struct.pack("<I", crc))
                else:
                    f.seek(s * 512); have = zlib.crc32(f.read(n * 512))
                    if crc != have or crc != struct.unpack_from("<I", c, s // 64 * 4)[0]: bad.append(s)
                at = s + n
            fails = 0
            if op == "dump": f.flush(); c.flush()
        except Lost as e:
            fails += 1; log("retry", fails, "at", at, e)
            if fails > 5: raise
            r.recover()
        if time.time() - tick > 60:
            tick = time.time(); v = (at - t0) / (tick - t); log("%.1f%%  %.0f kB/s  eta %.0f min" % (100 * at / sectors, v * .512, (sectors - at) / v / 60))
    if op == "dump": f.flush(); os.fsync(f.fileno()); c.flush(); log("dump complete", at * 512)
    else: log("verify: second read of whole card,", len(bad), "differing 32 KiB blocks", bad[:10])
def main():
    op = sys.argv[1]; d = sys.argv[2] if len(sys.argv) > 2 else None
    ident = json.load(open(d + "/manifest.json"))["identity"] if d else None
    r = Reader(ident, d + "/flash-at-emmc-copy.bin" if op == "dump" else None)
    try:
        st, sectors, regs, ext = r.info()
        log("status", st, "sectors", sectors, "bytes", sectors * 512, "| cache_ctrl", ext[33], "partition_config", ext[179], "boot_mult", ext[226], "gp", ext[143:155].hex())
        if st: raise SystemExit("card did not open")
        if op == "probe":
            a = b"".join(o for *_, o in r.stream(0, 64, True)); b = b"".join(o for *_, o in r.stream(0, 64, True))
            log("sector 0 stable", a == b, "FAT signature", a[510:512].hex(), a[82:90])
            for name, s in (("start", 0), ("16MiB in", 32768)):
                t = time.time(); n = sum(len(o) for *_, o in r.stream(s, 32768, True)); log(name, "%.0f kB/s" % (n / 1e3 / (time.time() - t)))
            t = time.time(); [0 for _ in r.stream(0, 32768, False)]; log("card-only %.0f kB/s" % (32768 * .512 / (time.time() - t)))
            return
        run(r, op, d, sectors)
        if op == "dump": run(r, "verify", d, sectors)
    finally:
        try: r.reset()
        except Exception as e: log("reset failed:", e)
main()
