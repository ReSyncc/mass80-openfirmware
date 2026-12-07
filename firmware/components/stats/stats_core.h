/*
 * stats core -- the portable part of the stats feature (docs/contracts/gaps1/README.md "Rows 10 and 11"; the screen's
 * data rules: design/screens/keyboard/stats.md, design/components/keyboard/stat.md, bar.md). No ESP-IDF, no LVGL:
 * compiled into the host unit tests (test_host/), used by stats_esp.c (the section, SUBSCRIBE, dbg.stats_layout) and
 * screen_stats.c (what each position draws).
 *
 *   layout     the profile section stats.cbor read into the layout the device keeps (stat ids in screen order, the
 *              cadence, its source), every case of fixtures/stats_section_cases.json
 *   subscribe  when the device asks for its cadence (system SUBSCRIBE after every activation while a session is live,
 *              from the link task's tick, never retried until the next activation) and what it was answered
 *   cards      what one position shows for a STATS sample: label, value and unit, note, bar fraction, live / stale /
 *              absent; the 24-segment quantisation rule and the solid fill
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "m80_cbor.h"
#include "m80_stats.h"
#include "profile.h"

#ifdef __cplusplus
extern "C" {
#endif

/* ------------------------------------------------------------------------------------------------ stat ids */
/* The seven stat ids of "Stat ids", in that table's order. */
typedef enum {
    STATS_CPU = 0,
    STATS_GPU,
    STATS_MEM,
    STATS_NET,
    STATS_CPU_TEMP,
    STATS_GPU_MEM,
    STATS_GPU_TEMP,
    STATS_ID_COUNT
} stats_id_t;

/** The id's wire name ("cpu", "gpu_temp", ...), NULL past the table. */
const char *stats_id_name(int id);
/** The id named by s[0..n), or -1 when it is not one of the seven. */
int stats_id_parse(const char *s, size_t n);

/* ------------------------------------------------------------------------------------------------ layout */
#define STATS_SHOWN_MAX 4
#define STATS_INTERVAL_DEFAULT 1000u
#define STATS_INTERVAL_MIN 250u
#define STATS_INTERVAL_MAX 60000u
#define STATS_SECTION_NAME "stats"
#define STATS_SECTION_MAX 256u   /* docs/contracts/profiles/README.md "Sections" */
#define STATS_STALE_MIN_MS 3000u

typedef struct {
    uint8_t n;                          /* 1..STATS_SHOWN_MAX */
    uint8_t shown[STATS_SHOWN_MAX];     /* stats_id_t, position 1 first */
    uint32_t interval_ms;
    bool from_section;                  /* "source": "section" (true) or "default" */
} stats_layout_t;

/** The neutral default: cpu, gpu, mem, net at 1000 ms, source "default" (the built screen). */
void stats_layout_default(stats_layout_t *l);
/**
 * A present stats.cbor: not one CBOR map, `v` other than 1 or `shown` not an array -> the whole file is ignored (the
 * default, source "default"). Otherwise source "section": entries of `shown` that are not text or not a known id are
 * skipped, repeats after the first are skipped, more than 4 are cut to the first 4, none left -> the default `shown`;
 * `interval_ms` absent, not a uint or outside 250..60000 -> 1000; unknown keys are ignored.
 */
void stats_layout_read(const uint8_t *data, size_t len, stats_layout_t *out);
/** The layout of an activation's section data: PRESENT is read as above, every other status is the default. */
void stats_layout_of(const profile_section_data_t *d, stats_layout_t *out);
bool stats_layout_equal(const stats_layout_t *a, const stats_layout_t *b);
/** The stale threshold of a cadence: 3 x interval_ms, never less than 3 s. */
uint32_t stats_stale_ms(uint32_t interval_ms);

/* The layout of the last activation, for every task (stats_layout_interval_ms() in stats_layout.h reads it too). The
 * device installs a lock (a spinlock: every access is a short copy); without one (host tests) there is none. Starts as
 * the default, generation 0. */
void stats_store_lock_ops(void (*lock)(void), void (*unlock)(void));
/** Keep l; true (and the generation goes up by one) when it differs from the layout kept so far. */
bool stats_store_set(const stats_layout_t *l);
/** A copy of the layout kept; returns its generation. */
uint32_t stats_store_get(stats_layout_t *out);

/* ------------------------------------------------------------------------------------------------ subscribe */
/* Link task state. `session` counts HELLOs: an answer that arrives after another HELLO belongs to an old session and
 * is ignored. */
typedef struct {
    bool pending;           /* an activation happened since the last tick */
    uint32_t session;
    bool has_subscribed;
    uint32_t subscribed;    /* the interval of the last SUBSCRIBE answered {} in this session */
    uint32_t sent;          /* SUBSCRIBEs sent since boot (log) */
} stats_sub_t;

void stats_sub_activated(stats_sub_t *s);
/** Every accepted HELLO: a new session (nothing subscribed in it yet). */
void stats_sub_hello(stats_sub_t *s);
/** The tick: true when a SUBSCRIBE is due now (an activation since the last tick, and a session live); the pending
 *  activation is consumed either way (one not seen while linked is never sent later). */
bool stats_sub_tick(stats_sub_t *s, bool linked);
/** The SUBSCRIBE sent in session `session` for `interval_ms` was answered: kind 1 RSP (payload a map: subscribed),
 *  3 ERR or -1 no answer (nothing; not retried). */
void stats_sub_answer(stats_sub_t *s, uint32_t session, uint32_t interval_ms, int kind, const uint8_t *payload,
                      size_t plen);
/** SUBSCRIBE's payload {"interval_ms": n} (no "keys"): its length, or -1 if it does not fit. */
int stats_subscribe_payload(uint32_t interval_ms, uint8_t *buf, size_t cap);
/** The value of GET dbg.stats_layout: {"shown": [text], "interval_ms", "source", "subscribed": uint | null}. */
void stats_layout_dbg(const stats_layout_t *l, const stats_sub_t *s, m80_cbor_writer_t *w);

/* ------------------------------------------------------------------------------------------------ cards */
typedef enum { STATS_LOOK_LIVE = 0, STATS_LOOK_STALE, STATS_LOOK_ABSENT } stats_look_t;

#define STATS_TEXT_LEN 8     /* a value: at most 4 characters ("31.5", "1023", "—" is 3 bytes) */
#define STATS_NOTE_LEN 40

/* One network value (net_up or net_down). */
typedef struct {
    bool absent;
    char value[STATS_TEXT_LEN];
    char unit[STATS_TEXT_LEN];     /* "" when absent */
} stats_net_t;

typedef struct {
    uint8_t id;                    /* stats_id_t */
    uint8_t hue;                   /* ui_hue_t: 1 red .. 8 pink (the card's; network: orange, its down arrow teal) */
    const char *label;             /* "CPU", "GPU ACTIVE", ... */
    stats_look_t look;
    char value[STATS_TEXT_LEN];    /* non-network: the value ("12", "7.9", "—" when absent) */
    char unit[STATS_TEXT_LEN];     /* "%", "GB", "°C"; "" when absent */
    char note[STATS_NOTE_LEN];     /* "" for none */
    bool warn;                     /* the note starts with the warn dot (stale) */
    bool has_bar;                  /* every card but network */
    uint64_t num, den;             /* bar fraction num / den (0 <= num <= den); den 0: nothing lit (track only) */
    stats_net_t up, down;          /* network only */
} stats_card_t;

/**
 * What stat `id` shows. gen: the sample's generation (0: none received yet, every card absent); age_ms: since that
 * sample arrived; stale_ms: the threshold (stats_stale_ms). Stale (age_ms >= stale_ms): the last values, note
 * "NO DATA <whole seconds> S" with the warn dot. A stat whose value is missing from the sample is absent: "—", no
 * unit, track only, note "NOT AVAILABLE" (network: a block whose value is missing shows "—" without its unit; both
 * missing: the card is absent).
 */
void stats_card_make(int id, const m80_stats_t *s, uint32_t gen, uint32_t age_ms, uint32_t stale_ms,
                     stats_card_t *c);

/* bar.md: lit = round(f x n), halves up; at least 1 if f > 0, at most n - 1 if f < 1. den 0 -> 0. */
int stats_bar_lit(uint64_t num, uint64_t den, int n);
/* Segment k of n in a bar w wide (gap 4): [x0, x1). */
void stats_bar_segment(int k, int n, int w, int *x0, int *x1);
/* Solid: the fill's width, round(f x w), at least h when f > 0; 0 for f = 0 or den 0. */
int stats_bar_fill(uint64_t num, uint64_t den, int w, int h);

/* Value formats (stats.md "Data shown"), exposed for the host tests. */
void stats_fmt_pct(char *b, size_t n, uint32_t x10);       /* 123 -> "12" (whole percent, halves up, 0..100) */
void stats_fmt_temp(char *b, size_t n, int32_t x10);       /* 455 -> "46", -55 -> "-6" (whole degrees) */
void stats_fmt_ghz(char *b, size_t n, uint32_t mhz);       /* 3200 -> "3.20" */
void stats_fmt_gb(char *b, size_t n, uint32_t mib);        /* 8123 -> "7.9", 131072 -> "128" (at most 4 chars) */
void stats_fmt_gb_total(char *b, size_t n, uint32_t mib);  /* 32768 -> "32", 7680 -> "7.5" */
void stats_fmt_rate(char *b, size_t n, char *unit, size_t un, uint64_t bytes_per_s); /* 1024 -> "1.0" "KB/s" */

#ifdef __cplusplus
}
#endif
