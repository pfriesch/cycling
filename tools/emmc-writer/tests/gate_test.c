#include <stdio.h>
#include <stdint.h>
#include "gate.h"

static int failures;

static void expect(int cond, const char *what) {
    if (!cond) {
        fprintf(stderr, "FAIL: %s\n", what);
        failures++;
    }
}

/* Test image geometry: LBA 5,570,560 .. 5,570,623 inclusive. */
#define T_LO 5570560u
#define T_HI 5570624u

static int gate(uint32_t idx, uint32_t flags, uint32_t start, uint32_t count,
                int armed, uint32_t sectors, uint32_t cache, uint32_t lo,
                uint32_t hi) {
    return c606_gate_allows(idx, flags, start, count, armed, sectors, cache, lo, hi);
}

static int write_cmd(uint32_t idx, uint32_t start, uint32_t count, int armed,
                     uint32_t sectors, uint32_t cache, uint32_t lo,
                     uint32_t hi) {
    return gate(idx, C606_CMD_WRITE_BIT, start, count, armed, sectors, cache, lo, hi);
}

int main(void) {
    const uint32_t ok_sectors = C606_EXPECTED_SECTORS;
    const uint32_t ok_cache = 0;

    /* The constants compiled into the two images. */
#ifdef TEST_IMAGE
    expect(C606_WRITE_LO == T_LO && C606_WRITE_HI == T_HI,
           "writer-test image window constants");
#else
    expect(C606_WRITE_LO == 0u && C606_WRITE_HI == C606_EXPECTED_SECTORS,
           "writer-full image range constants");
#endif

    /* The exact allowed command set: reader commands plus CMD24/CMD25.
     * CMD24/25 themselves require the write bit and an arm, tested below. */
    for (uint32_t i = 0; i < 64; i++) {
        int expected = (i <= 3) || i == 7 || i == 8 || i == 9 || i == 13 ||
                       i == 17 || i == 18 || i == 23;
        expect(gate(i, 0, 0, 0, 0, ok_sectors, ok_cache, 0, ok_sectors) == expected,
               "command allow list");
    }

    /* Explicitly named refused commands. */
    const uint32_t refused[] = {4, 5, 6, 10, 11, 12, 14, 15, 16, 19, 20, 21, 22,
                                26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38,
                                39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50, 51,
                                52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63};
    for (unsigned i = 0; i < sizeof(refused) / sizeof(refused[0]); i++) {
        uint32_t cmd = refused[i];
        expect(!gate(cmd, 0, 0, 0, 0, ok_sectors, ok_cache, 0, ok_sectors),
               "refused command");
        expect(!gate(cmd, C606_CMD_WRITE_BIT, T_LO, 1, 1, ok_sectors, ok_cache,
                     T_LO, T_HI),
               "refused command cannot gain write bit");
    }
    expect(!gate(24, 0, T_LO, 1, 1, ok_sectors, ok_cache, T_LO, T_HI),
           "CMD24 without write bit");
    expect(!gate(25, 0, T_LO, 64, 1, ok_sectors, ok_cache, T_LO, T_HI),
           "CMD25 without write bit");

    /* The write bit on any non-write command is refused. */
    const uint32_t nonwrite[] = {0, 1, 2, 3, 7, 8, 9, 13, 17, 18, 23};
    for (unsigned i = 0; i < sizeof(nonwrite) / sizeof(nonwrite[0]); i++) {
        expect(!gate(nonwrite[i], C606_CMD_WRITE_BIT, T_LO, 1, 1, ok_sectors,
                     ok_cache, T_LO, T_HI),
               "write bit only on CMD24/25");
    }

    /* Armed/disarmed, cache and geometry gates. */
    expect(write_cmd(24, T_LO, 1, 1, ok_sectors, ok_cache, T_LO, T_HI),
           "CMD24 allowed when armed");
    expect(!write_cmd(24, T_LO, 1, 0, ok_sectors, ok_cache, T_LO, T_HI),
           "disarmed refuses CMD24");
    expect(!write_cmd(25, T_LO, 2, 0, ok_sectors, ok_cache, T_LO, T_HI),
           "disarmed refuses CMD25");
    expect(!write_cmd(24, T_LO, 1, 1, ok_sectors, 1, T_LO, T_HI),
           "cache enabled refuses write");
    expect(!write_cmd(24, T_LO, 1, 1, ok_sectors - 1, ok_cache, T_LO, T_HI),
           "wrong sector count refuses write");
    expect(!write_cmd(24, T_LO, 1, 1, ok_sectors + 1, ok_cache, T_LO, T_HI),
           "wrong sector count refuses write (plus one)");

    /* The test window edges: 5,570,560 .. 5,570,623 inclusive. */
    expect(write_cmd(24, T_LO, 1, 1, ok_sectors, ok_cache, T_LO, T_HI),
           "test window first sector");
    expect(write_cmd(24, T_HI - 1, 1, 1, ok_sectors, ok_cache, T_LO, T_HI),
           "test window last sector");
    expect(write_cmd(25, T_LO, 64, 1, ok_sectors, ok_cache, T_LO, T_HI),
           "test window all 64 sectors");
    expect(!write_cmd(24, T_LO - 1, 1, 1, ok_sectors, ok_cache, T_LO, T_HI),
           "LBA 5,570,559 refused");
    expect(!write_cmd(24, T_HI, 1, 1, ok_sectors, ok_cache, T_LO, T_HI),
           "LBA 5,570,624 refused");
    expect(!write_cmd(25, T_LO - 1, 2, 1, ok_sectors, ok_cache, T_LO, T_HI),
           "run starting before window refused");
    expect(!write_cmd(25, T_HI - 1, 2, 1, ok_sectors, ok_cache, T_LO, T_HI),
           "run ending after window refused");
    expect(!write_cmd(25, T_LO, 65, 1, ok_sectors, ok_cache, T_LO, T_HI),
           "more than 64 sectors refused");
    expect(!write_cmd(24, T_LO, 0, 1, ok_sectors, ok_cache, T_LO, T_HI),
           "zero sectors refused");
    expect(!write_cmd(24, T_LO, 2, 1, ok_sectors, ok_cache, T_LO, T_HI),
           "CMD24 refuses two sectors");
    expect(!write_cmd(25, T_LO, 1, 1, ok_sectors, ok_cache, T_LO, T_HI),
           "CMD25 refuses one sector");

    /* Full-card image edges and uint32 overflow. */
    expect(write_cmd(24, 0, 1, 1, ok_sectors, ok_cache, 0, ok_sectors),
           "full range first sector");
    expect(write_cmd(24, C606_EXPECTED_SECTORS - 1, 1, 1, ok_sectors, ok_cache,
                     0, ok_sectors),
           "full range last sector");
    expect(!write_cmd(24, C606_EXPECTED_SECTORS, 1, 1, ok_sectors, ok_cache, 0,
                      ok_sectors),
           "full range one past end");
    expect(!write_cmd(25, C606_EXPECTED_SECTORS - 1, 2, 1, ok_sectors, ok_cache,
                      0, ok_sectors),
           "full range run crosses end");
    expect(!write_cmd(24, 0xffffffffu, 1, 1, ok_sectors, ok_cache, 0, ok_sectors),
           "uint32 overflow at end");
    expect(!write_cmd(25, 0xffffffffu - 63u, 64, 1, ok_sectors, ok_cache, 0,
                      ok_sectors),
           "uint32 overflow with count");
    expect(!c606_range_ok(0xffffffffu, 1, 0, 0xffffffffu),
           "range helper rejects end overflow");
    expect(!c606_range_ok(0xfffffffeu, 2, 0, 0xffffffffu),
           "range helper rejects wrapping end");
    expect(c606_range_ok(0xfffffffeu, 1, 0, 0xffffffffu),
           "range helper accepts last non-wrapping sector");
    expect(!c606_range_ok(0, 0, 0, ok_sectors), "range helper rejects count zero");
    expect(!c606_range_ok(0, 65, 0, ok_sectors), "range helper rejects count > 64");
    expect(!c606_range_ok(1, 1, 2, ok_sectors), "range helper rejects start below lo");
    expect(!c606_range_ok(0, ok_sectors + 1, 0, ok_sectors),
           "range helper rejects end above hi");

    /* Reads remain allowed without arming and on every geometry. */
    expect(gate(17, 0, 0, 0, 0, 0, 1, 0, ok_sectors), "read allowed unarmed");
    expect(gate(18, 0, 0, 0, 0, 0, 1, 0, ok_sectors), "multi read allowed unarmed");

    if (failures) {
        fprintf(stderr, "%d gate test(s) failed\n", failures);
        return 1;
    }
    printf("gate tests passed\n");
    return 0;
}
