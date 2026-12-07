/* system.STATS payload <-> m80_stats_t. Pure C (host-tested). */
#pragma once
#include <stdbool.h>
#include "m80_cbor.h"
#include "m80_stats.h"

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Parse a STATS map. Unknown keys and values of the wrong type are ignored; numbers are clamped to the
 * field's range; floats are accepted and truncated. Returns false only if body is not a map.
 */
bool m80_stats_parse(m80_cbor_item_t body, m80_stats_t *out);

/** Write the present fields as a CBOR map using the protocol's key names. */
void m80_stats_write(const m80_stats_t *s, m80_cbor_writer_t *w);

#ifdef __cplusplus
}
#endif
