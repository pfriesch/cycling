// Write-back C606 eMMC program. Runs from ESP32-S3 RAM (loaded through ROM
// download mode); flash is never touched. Register sequence follows
// ../emmc-reader/reader.c and
// pfriesch/cycling devices/c606/src/drivers/sdmmc.rs (GPL-3.0-or-later).
//
// Safety:
//   - issue() is the only place that starts a card command.
//   - It refuses every command outside C606_CMD_ALLOWED_MASK: only CMD24 and
//     CMD25 were added to the reader's allowed set. CMD6, 26, 27, 28, 29, 35,
//     36, 38, 42 and everything else stay refused.
//   - The controller's write bit is allowed only for CMD24/CMD25, only while
//     the card is armed, only when cache is off and the sector count is
//     7,733,248, and only when the whole transfer is inside the compiled
//     write range. writer-test.bin has LBA 5,570,560..5,570,623 hard-coded;
//     writer-full.bin allows the whole card. The host cannot widen either.
//   - Arming needs a device-generated random token from a separate request.
//     Any error, bad CRC, malformed request or card re-open disarms.
//   - Every write receives the whole block, checks its CRC before starting a
//     card command, writes, waits for programming to finish, reads the block
//     back into a different buffer and compares every byte before replying.
#include <stdint.h>
#include "gate.h"

typedef volatile uint32_t v32;
#define REG(a) (*(v32 *)(a))
#define SD(o) REG(0x60028000u + (o))
#define CTRL SD(0x00)
#define RINT SD(0x44)
#define STAT SD(0x48)
#define BMOD SD(0x80)
#define IDST SD(0x8c)
#define EP1 REG(0x60038000)
#define EP1C REG(0x60038004)
#define CLK_EN1 REG(0x600C001C)
#define RST_EN1 REG(0x600C0024)
#define ALLOWED C606_CMD_ALLOWED_MASK

extern void gpio_matrix_in(uint32_t gpio, uint32_t sig, int inv);
extern void gpio_matrix_out(uint32_t gpio, uint32_t sig, int inv, int oen_inv);
extern uint32_t crc32_le(uint32_t crc, const uint8_t *buf, uint32_t len);
extern uint32_t _bss_start, _bss_end;

enum {
    OK,
    E_TIMEOUT,
    E_RESP,
    E_DATA,
    E_DMA,
    E_CARD,
    E_REFUSED,
    E_RANGE,
    E_BADCRC,
    E_VERIFY,
    E_STATE
};
#define RUN C606_RUN_SECTORS
#define BYTES (RUN * 512)
typedef struct { v32 flags, sizes, buffer, next; } Desc;
static Desc desc[8] __attribute__((aligned(16)));
static uint8_t buf[2][BYTES] __attribute__((aligned(16)));
static uint8_t ext[512] __attribute__((aligned(16)));
static uint32_t cid[4], csd[4], ocr, sectors, ready, cache_ctrl;
static uint32_t pending_token, write_armed, write_issued;

#define WRITE_LO C606_WRITE_LO
#define WRITE_HI C606_WRITE_HI

static inline uint32_t cc(void) {
    uint32_t v;
    __asm__ volatile("rsr %0,ccount" : "=a"(v));
    return v;
}
#define MS 160000u        // 160 MHz
#define WAIT(cond, ms) ({ uint32_t t_ = cc(); int r_ = OK; while (!(cond)) if (cc() - t_ > (ms) * MS) { r_ = E_TIMEOUT; break; } r_; })
#define TRY(x) do { int e_ = (x); if (e_) return e_; } while (0)
static void delay_ms(uint32_t ms) { uint32_t t = cc(); while (cc() - t < ms * MS); }

static int accepted(void) { return WAIT(!(SD(0x2c) & (1u << 31)), 150); }

static int resp_err(uint32_t s) {
    if (s & ((1u << 1) | (1u << 6) | (1u << 8) | (1u << 12))) return E_RESP;
    return OK;
}

/*
 * The single place that starts a card command. `start` and `count` describe
 * the sector transfer for CMD24/CMD25 and are ignored for other commands.
 */
static int issue(uint32_t idx, uint32_t arg, uint32_t flags, uint32_t start,
                 uint32_t count) {
    if (!c606_gate_allows(idx, flags, start, count, (int)write_armed, sectors,
                          cache_ctrl, WRITE_LO, WRITE_HI))
        return E_REFUSED;
    if (idx == 24u || idx == 25u) write_issued = 1;
    SD(0x28) = arg;
    SD(0x2c) = idx | flags | (1u << 16) | (1u << 29) | (1u << 31);
    return accepted();
}
#define R_SHORT ((1u << 6) | (1u << 8))
#define R_OCR   (1u << 6)
#define R_LONG  ((1u << 6) | (1u << 7) | (1u << 8))
#define F_WAIT  (1u << 13)
#define F_DATA  (1u << 9)
#define R1_ERR  0xfdffe088u

static int cmd(uint32_t idx, uint32_t arg, uint32_t flags, uint32_t *out) {
    TRY(WAIT(((STAT >> 4) & 15) == 0, 150));
    RINT = 0x1146;
    TRY(issue(idx, arg, flags, 0, 0));
    TRY(WAIT(RINT & ((1u << 1) | (1u << 2) | (1u << 6) | (1u << 8)), 150));
    TRY(resp_err(RINT));
    if (out) {
        out[0] = SD(0x30);
        if (flags & (1u << 7)) {
            out[1] = SD(0x34);
            out[2] = SD(0x38);
            out[3] = SD(0x3c);
        }
    }
    RINT = 0x1146;
    return OK;
}

static int r1(uint32_t idx, uint32_t arg, uint32_t flags) {
    uint32_t r;
    TRY(cmd(idx, arg, R_SHORT | flags, &r));
    return (r & R1_ERR) ? E_CARD : OK;
}

static int stop_dma(void) {
    SD(0x90) = 0;
    BMOD &= ~((1u << 7) | (1u << 1));
    CTRL &= ~(1u << 25);
    CTRL |= 1u << 2;
    return WAIT(!(CTRL & (1u << 2)), 150);
}

/*
 * Start one data command. For CMD24/CMD25 `write` is set and issue() checks
 * the write bit, armed state, card geometry and sector range before the CMD
 * register is touched. The descriptor chain is the reader's IDMAC chain.
 */
static int data_start(uint32_t idx, uint32_t arg, uint8_t *ptr, uint32_t len,
                      uint32_t start, uint32_t count, int write) {
    if (count == 0u || count > RUN || len != count * 512u) return E_RANGE;
    if ((idx == 24u || idx == 25u) != (write != 0)) return E_REFUSED;
    if (count > 1) TRY(r1(23, count, 0));
    TRY(WAIT(((STAT >> 4) & 15) == 0, 150));
    TRY(stop_dma());
    CTRL |= 1u << 1;
    TRY(WAIT(!(CTRL & (1u << 1)), 150));
    RINT = ~0u;
    IDST = ~0u;
    SD(0x1c) = 512;
    SD(0x20) = len;
    uint32_t n = (len + 4095) / 4096;
    if (n > 8u) return E_RANGE;
    for (uint32_t i = 0; i < n; i++) {
        uint32_t left = len - i * 4096;
        desc[i].sizes = left > 4096 ? 4096 : left;
        desc[i].buffer = (uint32_t)ptr + i * 4096;
        desc[i].next = i + 1 < n ? (uint32_t)&desc[i + 1] : 0;
        desc[i].flags = (1u << 31) | (1u << 4) | (i == 0 ? 1u << 3 : 0) |
                        (i + 1 == n ? 1u << 2 : 0);
    }
    __asm__ volatile("" ::: "memory");
    CTRL |= (1u << 5) | (1u << 25);
    BMOD |= 1;
    SD(0x90) = 0;
    SD(0x88) = (uint32_t)desc;
    BMOD |= (1u << 7) | (1u << 1);
    SD(0x84) = 1;
    uint32_t flags = R_SHORT | F_DATA | F_WAIT;
    if (write) flags |= C606_CMD_WRITE_BIT;
    int e = issue(idx, arg, flags, start, count);
    if (e) stop_dma();
    return e;
}

static int data_finish(uint32_t len) {
    int e = OK;
    uint32_t n = (len + 4095) / 4096;
    e = WAIT(RINT & ((1u << 1) | (1u << 2) | (1u << 6) | (1u << 8) | (1u << 12)), 150);
    if (!e) e = resp_err(RINT);
    if (!e && (SD(0x30) & R1_ERR)) e = E_CARD;
    if (!e) e = WAIT((RINT & ((1u << 3) | (1u << 7) | (1u << 9) | (1u << 10) | (1u << 11) | (1u << 13) | (1u << 15))) || (IDST & 0x14), 1000);
    if (!e && (RINT & ((1u << 7) | (1u << 9) | (1u << 10) | (1u << 11) | (1u << 13) | (1u << 15)))) e = E_DATA;
    if (!e && (IDST & 0x14)) e = E_DMA;
    for (uint32_t i = 0; !e && i < n; i++) e = WAIT(!(desc[i].flags >> 31), 150);
    if (stop_dma() && !e) e = E_DMA;
    RINT = ~0u;
    IDST = ~0u;
    return e;
}

/*
 * Wait for programming to end: STATUS bit 9 clears, then CMD13 reports
 * READY_FOR_DATA and CURRENT_STATE == TRAN (4). The firmware driver allows
 * 500 ms; allow 5 s and report the time in milliseconds.
 */
static int wait_ready(uint32_t *ms) {
    uint32_t t0 = cc();
    int e = WAIT(!(STAT & (1u << 9)), 5000);
    if (e) {
        *ms = (cc() - t0) / MS;
        return e;
    }
    for (;;) {
        uint32_t st = 0;
        e = cmd(13, 1u << 16, R_SHORT, &st);
        if (e) break;
        if (st & R1_ERR) {
            e = E_CARD;
            break;
        }
        if ((st & (1u << 8)) && (((st >> 9) & 15u) == 4u)) {
            e = OK;
            break;
        }
        if (cc() - t0 > 5000u * MS) {
            e = E_TIMEOUT;
            break;
        }
    }
    *ms = (cc() - t0) / MS;
    return e;
}

static int read_block(uint32_t start, uint32_t count, uint8_t *dst) {
    if (count == 0u || count > RUN) return E_RANGE;
    uint32_t len = count * 512u;
    TRY(data_start(count > 1 ? 18 : 17, start, dst, len, start, count, 0));
    return data_finish(len);
}

static int bytes_equal(const uint8_t *a, const uint8_t *b, uint32_t len) {
    for (uint32_t i = 0; i < len; i++) if (a[i] != b[i]) return 0;
    return 1;
}

static int set_clock(uint32_t div) {
    SD(0x10) &= ~2u;
    /* update-clock command, not a card command */
    SD(0x28) = 0;
    SD(0x2c) = (1u << 21) | (1u << 13) | (1u << 16) | (1u << 31);
    TRY(accepted());
    SD(0x0c) = (SD(0x0c) & ~0xcu) | 4;
    SD(0x08) = (SD(0x08) & ~0xff00u) | div << 8;
    SD(0x10) |= 2u | (2u << 16);
    SD(0x28) = 0;
    SD(0x2c) = (1u << 21) | (1u << 13) | (1u << 16) | (1u << 31);
    return accepted();
}

static void iomux(uint32_t pin, int out) {
    (void)out; // GPIO function, drive 2, pull-up, input enabled
    REG(0x60009004u + pin * 4) = (1u << 12) | (2u << 10) | (1u << 9) | (1u << 8);
}

static int card_open(void) {
    ready = 0;
    write_armed = 0;
    pending_token = 0;
    write_issued = 0;
    CLK_EN1 |= 1u << 7;
    RST_EN1 |= 1u << 7;
    RST_EN1 &= ~(1u << 7);
    REG(0x60004008) = (1u << 13) | (1u << 14) | (1u << 16);  // GPIO_OUT_W1TS: idle high
    int pins[] = {13, 14, 16, 17, 18, 15};
    for (int i = 0; i < 6; i++) iomux(pins[i], 0);
    REG(0x60004028) = (1u << 17) | (1u << 18) | (1u << 15);      // D1-D3 stay inputs
    gpio_matrix_out(13, 173, 0, 0);
    gpio_matrix_out(14, 179, 0, 0);
    gpio_matrix_in(14, 179, 0);
    gpio_matrix_out(16, 213, 0, 0);
    gpio_matrix_in(16, 213, 0);
    REG(0x60004024) = (1u << 13) | (1u << 14) | (1u << 16);      // ENABLE_W1TS
    SD(0x800) = 1u | (1u << 13) | (1u << 17) | (1u << 23);
    CTRL |= 7;
    TRY(WAIT(!(CTRL & 7), 150));
    SD(0x14) = ~0u;
    RINT = ~0u;
    IDST = ~0u;
    SD(0x24) = 0;
    SD(0x90) = 0;
    CTRL &= ~(1u << 4);
    SD(0x18) &= ~((1u << 1) | (1u << 17));                   // one-bit bus
    TRY(set_clock(100));                               // 400 kHz
    RINT = 4;
    SD(0x28) = 0;
    SD(0x2c) = (1u << 15) | (1u << 13) | (1u << 16) | (1u << 31);     // 80 idle clocks
    TRY(accepted());
    TRY(WAIT(RINT & 4, 150));
    RINT = 4;
    TRY(cmd(0, 0, 0, 0));
    delay_ms(20);
    uint32_t t = cc();
    do {
        TRY(cmd(1, 0x40ff8080, R_OCR, &ocr));
        if (cc() - t > 1500 * MS) return E_TIMEOUT;
    } while (!(ocr >> 31));
    if (!(ocr >> 30 & 1)) return E_CARD;               // sector addressing expected
    TRY(cmd(2, 0, R_LONG, cid));
    TRY(r1(3, 1u << 16, 0));
    TRY(cmd(9, 1u << 16, R_LONG, csd));
    TRY(r1(7, 1u << 16, F_WAIT));
    TRY(WAIT(!(STAT & (1u << 9)), 500));
    TRY(data_start(8, 0, ext, 512, 0, 1, 0));
    TRY(data_finish(512));
    sectors = ext[212] | ext[213] << 8 | ext[214] << 16 | (uint32_t)ext[215] << 24;
    cache_ctrl = ext[33];
    if (!sectors) return E_CARD;
    TRY(set_clock(2));                                 // 20 MHz
    ready = 1;
    return OK;
}

static void tx(const void *p, uint32_t n) {
    const uint8_t *b = p;
    while (n--) {
        while (!(EP1C & 2));
        EP1 = *b++;
    }
}
static void flush(void) { EP1C = 1; }
static uint8_t rx(void) {
    while (!(EP1C & 4));
    return EP1;
}

static void frame(uint32_t status, uint32_t sector, uint32_t n, uint32_t mask,
                  uint32_t crc) {
    uint32_t h[7] = {0x50523643, status, sector, n, mask, crc, 0};
    h[6] = crc32_le(0, (uint8_t *)h, 24);
    tx(h, 28);
}

static uint32_t uniform(const uint8_t *p, uint32_t len) {
    const uint32_t *w = (const uint32_t *)p, v = p[0] * 0x01010101u;
    for (uint32_t i = 0; i < len / 4; i++) if (w[i] != v) return 0;
    return 1;
}

static void stream(uint32_t start, uint32_t count, int data) {
    uint32_t end = start + count, at = start;
    int k = 0;
    if (!ready || !count || (count % 8) || end < start || end > sectors) {
        write_armed = 0;
        pending_token = 0;
        frame(E_RANGE, start, 0, 0, 0);
        return;
    }
    uint32_t n = count > RUN ? RUN : count;
    int e = data_start(18, at, buf[k], n * 512, at, n, 0);
    while (at < end) {
        if (!e) e = data_finish(n * 512);
        if (e) {
            stop_dma();
            ready = 0;
            write_armed = 0;
            pending_token = 0;
            frame(e, at, 0, 0, 0);
            return;
        }
        uint32_t next = at + n, nn = end - next > RUN ? RUN : end - next;
        uint8_t *p = buf[k];
        if (nn) e = data_start(18, next, buf[k ^ 1], nn * 512, next, nn, 0);
        uint32_t mask = 0, crc = crc32_le(0, p, n * 512);
        if (data) for (uint32_t i = 0; i < n / 8; i++) mask |= uniform(p + i * 4096, 4096) << i;
        frame(OK, at, n, mask, crc);
        if (data) for (uint32_t i = 0; i < n / 8; i++) tx(p + i * 4096, mask >> i & 1 ? 1 : 4096);
        at = next;
        n = nn;
        k ^= 1;
    }
}

static uint32_t new_token(void) {
    /* APB_CTRL WIFI_CLK_EN bit 15 enables the hardware RNG; data is at
     * 0x6003507c. Mix it with the cycle counter so the token is fresh even
     * when the RF subsystem has supplied no entropy since reset. */
    REG(0x60026014u) |= 1u << 15;
    uint32_t v = REG(0x6003507Cu);
    v ^= REG(0x6003507Cu) << 13;
    v ^= cc();
    return v ? v : 1u;
}

/*
 * Write one block from buf[0], verify it into buf[1], and reply only after
 * every byte matches. If anything fails after the write command was started,
 * the card is re-opened and the block is read back once instead of resending.
 */
static int write_one(uint32_t start, uint32_t count, uint32_t *ms,
                     int *recovered) {
    uint32_t len = count * 512u;
    int e;
    *ms = 0;
    *recovered = 0;
    write_issued = 0;
    e = data_start(count > 1 ? 25 : 24, start, buf[0], len, start, count, 1);
    if (!e) e = data_finish(len);
    if (!e) e = wait_ready(ms);
    if (!e) {
        e = read_block(start, count, buf[1]);
        if (!e && !bytes_equal(buf[0], buf[1], len)) e = E_VERIFY;
    }
    if (!e) {
        write_issued = 0;
        return OK;
    }
    if (!write_issued) {
        stop_dma();
        return e;
    }
    write_issued = 0;
    write_armed = 0;
    pending_token = 0;
    int re = card_open();
    if (re) return re;
    re = read_block(start, count, buf[1]);
    if (re) return re;
    if (!bytes_equal(buf[0], buf[1], len)) return E_VERIFY;
    *recovered = 1;
    return OK;
}

void __attribute__((section(".entry"), noreturn)) entry(void) {
    uint32_t ps;
    __asm__ volatile("rsil %0,15" : "=a"(ps));
    for (uint32_t *p = &_bss_start; p < &_bss_end; p++) *p = 0;
    REG(0x600080B0) = 0x50D83AA1;
    REG(0x60008098) = 0;
    REG(0x600080B0) = 0; // RTC watchdog off
    REG(0x600C0010) = (REG(0x600C0010) & ~3u) | 1;             // 160 MHz, PLL
    REG(0x600C0060) = (REG(0x600C0060) & ~(3u << 10)) | (1u << 10);
    int e = card_open();
    for (;;) {
        static const char magic[] = "C6RQ";
        uint32_t found = 0;
        while (found < 4) {
            uint8_t c = rx();
            found = c == magic[found] ? found + 1 : (c == 'C');
        }
        uint32_t q[4];
        for (int i = 0; i < 16; i++) ((uint8_t *)q)[i] = rx();
        if (crc32_le(0, (uint8_t *)q, 12) != q[3]) {
            write_armed = 0;
            pending_token = 0;
            continue;
        }
        uint32_t op = q[0], a = q[1], b = q[2];
        if (op == 1) {
            if (e) {
                write_armed = 0;
                pending_token = 0;
            }
            uint32_t pay[9] = {cid[0], cid[1], cid[2], cid[3], csd[0], csd[1], csd[2], csd[3], ocr};
            frame(e, sectors, 0, 0, crc32_le(0, ext, 512));
            tx(pay, 36);
            tx(ext, 512);
        } else if (op == 2) {
            stream(a, b, 1);
        } else if (op == 3) {
            stream(a, b, 0);
        } else if (op == 4) { // reboot into the installed firmware via the RTC watchdog
            write_armed = 0;
            pending_token = 0;
            cmd(0, 0, 0, 0);
            frame(OK, 0, 0, 0, 0);
            flush();
            delay_ms(50);
            REG(0x600080B0) = 0x50D83AA1;
            REG(0x6000809C) = 2000;
            REG(0x60008098) = (1u << 31) | (5u << 28) | (1u << 8) | 2;
            REG(0x600080B0) = 0;
            for (;;);
        } else if (op == 5) {
            e = card_open();
            frame(e, sectors, 0, 0, 0);
        } else if (op == 6) { // request a fresh arming token; disarms
            write_armed = 0;
            pending_token = 0;
            if (!ready || e) {
                frame(E_STATE, 0, 0, 0, 0);
            } else {
                pending_token = new_token();
                frame(OK, pending_token, 0, 0, 0);
            }
        } else if (op == 7) { // arm with the token from op 6
            if (a != 0 && a == pending_token && ready && !e &&
                sectors == C606_EXPECTED_SECTORS && cache_ctrl == 0) {
                write_armed = 1;
                pending_token = 0;
                frame(OK, 0, 0, 0, 0);
            } else {
                write_armed = 0;
                pending_token = 0;
                frame(E_REFUSED, 0, 0, 0, 0);
            }
        } else if (op == 8) { // prepare a write; host sends payload after OK
            if (!ready || e || !write_armed ||
                sectors != C606_EXPECTED_SECTORS || cache_ctrl != 0 ||
                b == 0 || b > RUN || !c606_range_ok(a, b, WRITE_LO, WRITE_HI)) {
                write_armed = 0;
                pending_token = 0;
                frame(E_REFUSED, a, b, 0, 0);
            } else {
                frame(OK, a, b, 0, 0);
                flush();
                uint32_t len = b * 512u;
                for (uint32_t i = 0; i < len; i++) buf[0][i] = rx();
                uint32_t pcrc = 0;
                for (int i = 0; i < 4; i++) ((uint8_t *)&pcrc)[i] = rx();
                if (crc32_le(0, buf[0], len) != pcrc) {
                    write_armed = 0;
                    pending_token = 0;
                    frame(E_BADCRC, a, b, 0, 0);
                } else {
                    uint32_t ms = 0;
                    int recovered = 0;
                    int we = write_one(a, b, &ms, &recovered);
                    if (we) {
                        write_armed = 0;
                        pending_token = 0;
                    }
                    uint32_t flags = (ms & 0x7fffffffu) | (recovered ? 0x80000000u : 0u);
                    frame(we, a, b, flags, crc32_le(0, buf[0], len));
                }
            }
        } else {
            write_armed = 0;
            pending_token = 0;
            frame(E_REFUSED, a, b, 0, 0);
        }
        flush();
    }
}
