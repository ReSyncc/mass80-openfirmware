/* control.HELLO request/response payloads and the boot id (docs/PROTOCOL.md). Pure C (host-tested). */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "m80_cbor.h"

#ifdef __cplusplus
extern "C" {
#endif

#define M80_HOST_ID_LEN 16
#define M80_PROFILE_REV_LEN 8

/** What a HELLO request carried. Absent or mistyped keys leave the field empty / has_* false. (The struct tag is
 * what M80_ON_HELLO hooks receive, m80_reg.h.) */
typedef struct m80_hello_req {
    uint64_t proto;                    /* 0 if absent */
    char host[32];                     /* truncated to fit */
    char host_ver[24];
    bool has_max_frame;
    uint64_t max_frame;
    /* session identity (v1 clarifications; optional) */
    bool has_host_id;                  /* only a byte string of exactly 16 bytes counts */
    uint8_t host_id[M80_HOST_ID_LEN];
    char host_name[64];
    bool has_profile_rev;              /* only a byte string of exactly 8 bytes counts */
    uint8_t profile_rev[M80_PROFILE_REV_LEN];
} m80_hello_req_t;

/** Parse a HELLO request. Unknown keys are ignored. Returns false only if body is not a map. */
bool m80_hello_parse(m80_cbor_item_t body, m80_hello_req_t *out);

typedef struct {
    const char *fw;
    const char *fw_ver;
    const uint8_t *device_id;
    size_t device_id_len;              /* 6..16 */
    uint32_t max_frame;
    const char *const *caps;
    size_t ncaps;
    uint32_t boot_id;
    const char *build;                 /* optional: "<16 hex digits of the ELF SHA-256>-<profile>"; NULL = omitted */
} m80_hello_rsp_t;

/** Write the HELLO response map. */
void m80_hello_write_rsp(m80_cbor_writer_t *w, const m80_hello_rsp_t *r);

/**
 * Boot id for this boot: the low 16 bits are the persisted boot counter (so consecutive boots always differ,
 * even when the RNG has little entropy this early), the high 16 bits come from the hardware RNG (so a counter
 * reset by an NVS erase still yields a fresh value). Never 0. In the emulator the RNG reads 0, which keeps
 * runs deterministic: boot_id == boot counter.
 */
uint32_t m80_boot_id_make(uint32_t boot_count, uint32_t random);

#ifdef __cplusplus
}
#endif
