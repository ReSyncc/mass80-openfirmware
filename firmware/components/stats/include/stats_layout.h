/*
 * The stats layout the device keeps (docs/contracts/gaps1/README.md "Rows 10 and 11"), for other components: the
 * active layout's cadence, so Home's strips go stale on the same rule as the Stats screen (3 x interval_ms, never
 * less than 3 s; docs/contracts/home/README.md "Stats strip", request G1). Owner gaps1-stats-fw.
 */
#pragma once
#include <stdint.h>

uint32_t stats_layout_interval_ms(void); /* the active layout's interval_ms (1000 for the default); any task */
