/*
 * A read-only look into an ESP-IDF NVS partition, for the safe-mode decision (docs/contracts/hw-align: the stored
 * panel id is "read early with every error tolerated ... the early path never erases or writes NVS").
 *
 * nvs_flash_init() is not an option there: when it finds a page in an intermediate state (power lost during a write
 * or a page copy) it completes or erases it, i.e. it writes. This reader only ever reads, through a callback, and
 * answers "missing" for anything it does not understand -- a corrupt page or entry, an unknown page version, a key
 * stored with another type -- so the worst it can do is report "not armed".
 *
 * Format (ESP-IDF v5.x nvs_flash, page version 2 = 0xFE; the vendor's NVS on the owner's unit has the same layout):
 * 4096-byte pages; header: state u32 (0xFFFFFFFE active, 0xFFFFFFFC full, 0xFFFFFFF8 freeing -- the pages that hold
 * data), sequence number u32, version u8, CRC-32 of bytes 4..27 at 28; entry state table at 32 (2 bits per entry:
 * 3 empty, 2 written, 0 erased); 126 entries of 32 bytes from offset 64: namespace index u8, type u8 (0x01 = u8),
 * span u8, chunk index u8, CRC-32 of the other 28 bytes, key[16], data[8]. A namespace is a u8 entry in namespace 0
 * named after it whose value is its index. CRCs are esp_rom_crc32_le(0xffffffff, ...). When a key appears more than
 * once (a write interrupted between "new entry written" and "old entry erased"), the newest wins: higher page
 * sequence number, then higher entry index.
 *
 * Portable C, host-tested (test_host/test_safemode_nvs.c).
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define SM_NVS_PAGE_SIZE 4096u

typedef enum {
    SM_NVS_FOUND = 0,
    SM_NVS_MISSING,           /* no live entry (also: corrupt / unknown pages and entries, which are skipped) */
    SM_NVS_READ_ERROR,        /* the callback failed */
} sm_nvs_status_t;

/** Read n bytes at `offset` of the partition into buf; false on any error. */
typedef bool (*sm_nvs_read_t)(void *ctx, uint32_t offset, void *buf, size_t n);

/** Find the u8 `ns`/`key` in a partition of `part_size` bytes. `page` is scratch space of SM_NVS_PAGE_SIZE bytes. */
sm_nvs_status_t sm_nvs_get_u8(sm_nvs_read_t read, void *ctx, uint32_t part_size, uint8_t *page, const char *ns,
                              const char *key, uint8_t *out);

#ifdef __cplusplus
}
#endif
