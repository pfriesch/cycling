#ifndef C606_GATE_H
#define C606_GATE_H

#include <stdint.h>

/*
 * The C606 eMMC writer's command safety gate.
 *
 * Keep this header free of hardware access so the same logic can be compiled
 * natively by tests/gate_test.c. writer.c's issue() calls c606_gate_allows()
 * before it writes the SDHOST CMD register; issue() remains the only place
 * that starts a card command.
 */

#define C606_EXPECTED_SECTORS 7733248u
#define C606_RUN_SECTORS 64u

/* Compiled write range. writer-test.bin cannot leave the 64-sector test
 * window; writer-full.bin allows the whole card. */
#ifdef TEST_IMAGE
#define C606_WRITE_LO 5570560u
#define C606_WRITE_HI 5570624u
#else
#define C606_WRITE_LO 0u
#define C606_WRITE_HI C606_EXPECTED_SECTORS
#endif

/*
 * Reader commands plus only CMD24 and CMD25.
 *
 * Allowed: CMD0, CMD1, CMD2, CMD3, CMD7, CMD8 (EXT_CSD), CMD9, CMD13,
 * CMD17, CMD18, CMD23, CMD24, CMD25.
 * Refused: everything else, including CMD6 (SWITCH), CMD26, 27, 28, 29,
 * CMD35, 36, 38 and CMD42.
 */
#define C606_CMD_ALLOWED_MASK \
    ((1u << 0) | (1u << 1) | (1u << 2) | (1u << 3) | (1u << 7) | \
     (1u << 8) | (1u << 9) | (1u << 13) | (1u << 17) | (1u << 18) | \
     (1u << 23) | (1u << 24) | (1u << 25))

/* The controller's CMD register read/write bit (bit 10). */
#define C606_CMD_WRITE_BIT (1u << 10)

static int c606_range_ok(uint32_t start, uint32_t count, uint32_t lo,
                         uint32_t hi) {
    if (count == 0u || count > C606_RUN_SECTORS) return 0;
    /* start + count is the exclusive end; reject any wrap. */
    if (start > 0xffffffffu - count) return 0;
    if (start + count < start) return 0;
    return start >= lo && start + count <= hi;
}

static int c606_gate_allows(uint32_t idx, uint32_t flags, uint32_t start,
                            uint32_t count, int armed, uint32_t sectors,
                            uint32_t cache_ctrl, uint32_t lo, uint32_t hi) {
    if (idx > 31u) return 0;
    if (((C606_CMD_ALLOWED_MASK >> idx) & 1u) == 0u) return 0;

    int is_write = (idx == 24u || idx == 25u);
    int write_bit = (flags & C606_CMD_WRITE_BIT) != 0u;

    if (is_write) {
        if (!write_bit) return 0;
        if (!armed) return 0;
        if (sectors != C606_EXPECTED_SECTORS) return 0;
        if (cache_ctrl != 0u) return 0;
        if (!c606_range_ok(start, count, lo, hi)) return 0;
        if (idx == 24u && count != 1u) return 0;
        if (idx == 25u && count <= 1u) return 0;
        return 1;
    }

    /* No other command may set the controller's write bit. */
    if (write_bit) return 0;
    return 1;
}

#endif
