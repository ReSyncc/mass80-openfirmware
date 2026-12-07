/*
 * home core -- the portable part of Home (docs/contracts/home/README.md "On the device: Home"; design
 * design/screens/keyboard/home.md, design/components/keyboard/{widget-panel,stats-strip,clock,chip}.md). No ESP-IDF,
 * no LVGL: compiled into the host unit tests (test_host/), used by the screen (screen_home.c), the stats strip
 * (home_strip.c) and the diagnostics (home_esp.c).
 *
 *   section    home.cbor read into what Home shows ("The profile section home.cbor" "Reading", every row)
 *   stacking   the widget panels' y from their heights ("Widgets shown", decision H3)
 *   strip      the stats strip's columns from an entry and its values from a STATS sample ("Stats strip",
 *              fixtures/strip_format.json)
 *   chip       the computer's name as the chip shows it, and the cut with "..." to the room left ("Chip")
 *   date       the two date forms ("Clock")
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <time.h>
#include "m80_stats.h"

#ifdef __cplusplus
extern "C" {
#endif

/* ------------------------------------------------------------------------------------------------ geometry */
#define HOME_W 480
#define HOME_X0 16                    /* size.margin: every box between x 16 and 464 */
#define HOME_BOX_W 448
#define HOME_WIDGETS_Y 132            /* the widget area starts here ... */
#define HOME_WIDGETS_END 464          /* ... and a panel may end at most here */
#define HOME_WIDGET_GAP 12
#define HOME_SHOWN_MAX 4              /* media and three strips at the most (v1 sizes) */

/* ------------------------------------------------------------------------------------------------ section */
#define HOME_SECTION_NAME "home"
#define HOME_SECTION_MAX 1024u        /* docs/contracts/profiles/README.md "Sections" */
#define HOME_SECTION_ORDER 200        /* after the theme's 100 */
#define HOME_ENTRIES_MAX 8            /* "more than 8 entries: the first 8 are considered" */
#define HOME_KIND_MAX 24              /* a longer kind can name no registered widget: skipped */

/* dbg.home "section", in that order */
typedef enum {
    HOME_SEC_NONE = 0,                /* the neutral profile */
    HOME_SEC_ABSENT,                  /* the active profile has no home.cbor */
    HOME_SEC_PRESENT,                 /* read */
    HOME_SEC_UNREADABLE,              /* TOO_LARGE or UNREADABLE */
    HOME_SEC_MALFORMED,               /* not CBOR, not a map, v absent or not a uint */
    HOME_SEC_VERSION,                 /* v a uint other than 1 */
} home_sec_status_t;

/* What the activation handed over (profile.h's profile_section_status_t, without the dependency). */
typedef enum {
    HOME_IN_NONE = 0,
    HOME_IN_ABSENT,
    HOME_IN_PRESENT,
    HOME_IN_TOO_LARGE,
    HOME_IN_UNREADABLE,
} home_in_status_t;

typedef struct {
    uint16_t off, len;                /* the entry's CBOR map: raw[off .. off + len) */
    char kind[HOME_KIND_MAX];
} home_entry_t;

typedef struct {
    home_sec_status_t status;
    bool media;                       /* the media widget may show (true for the defaults) */
    uint8_t n;                        /* usable entries (a map with a text kind), in order */
    home_entry_t entry[HOME_ENTRIES_MAX];
    uint16_t len;                     /* the section's bytes (PRESENT only, else 0) */
    uint8_t raw[HOME_SECTION_MAX];
} home_section_t;

/** The defaults (media on, no strips) with that status. */
void home_section_default(home_section_t *s, home_sec_status_t status);
/** "Reading": what Home makes of an activation's section. data/len only for HOME_IN_PRESENT (len <= 1024; more is
 *  read as TOO_LARGE). Never fails: anything wrong falls back as the table says. */
void home_section_read(home_in_status_t in, const uint8_t *data, size_t len, home_section_t *out);
/** Same status, media and entries (the bytes they show). */
bool home_section_equal(const home_section_t *a, const home_section_t *b);
const char *home_sec_status_name(home_sec_status_t s);
/** The entry's bytes in its section. */
static inline const uint8_t *home_entry_bytes(const home_section_t *s, int i) { return s->raw + s->entry[i].off; }

/* ------------------------------------------------------------------------------------------------ stacking */
/**
 * Panels placed from y 132, 12 apart, in the given order (media first, then the entries): a height of 0 or less takes
 * no room (y -1); the first panel that would end below y 464 is left out, and every one after it (y -1). Returns the
 * number placed.
 */
int home_stack(const int *h, int n, int *y);

/* ------------------------------------------------------------------------------------------------ strip */
#define HOME_STRIP_COLS 3
#define HOME_STRIP_TEXT 8             /* a value: at most 4 characters ("100%", "-99°", "—" is 3 bytes) */

/* The six strip ids ("Stats strip"; the gaps1 contract's stat ids without net) */
typedef enum {
    HOME_STAT_CPU = 0,
    HOME_STAT_GPU,
    HOME_STAT_MEM,
    HOME_STAT_GPU_MEM,
    HOME_STAT_CPU_TEMP,
    HOME_STAT_GPU_TEMP,
    HOME_STAT_COUNT
} home_stat_t;

typedef struct {
    const char *key;                  /* the stat id: "cpu", ... */
    const char *label;                /* "CPU", "GPU MEM", "TEMP", ... */
    uint8_t hue;                      /* ui_hue_t: 1 red .. 8 pink (the Stats page's hue of that measure) */
} home_stat_info_t;

/** The strip id named by s[0..n), or -1 (any other text, "net" included). */
int home_stat_parse(const char *s, size_t n);
/** The id's key, label and hue; NULL out of range. */
const home_stat_info_t *home_stat_info(int id);
/**
 * A stats entry's columns: cols[k] is a home_stat_t or -1 (an empty column: no square, label or value). False when
 * the entry is not usable (not a map, keys absent or not an array): the strip is skipped and takes no room.
 */
bool home_strip_cols(const uint8_t *entry, size_t len, int cols[HOME_STRIP_COLS]);
/** The value a column shows for a sample (fixtures/strip_format.json); false and "—" (U+2014) when the sample lacks it
 *  (s NULL: nothing received yet). */
bool home_strip_value(int id, const m80_stats_t *s, char *buf, size_t n);
/** The stale threshold: 3 x the stats layout's interval_ms, never less than 3 s (the Stats screen's rule). */
uint32_t home_strip_stale_ms(uint32_t interval_ms);

/* ------------------------------------------------------------------------------------------------ chip */
#define HOME_CHIP_TEXT 52             /* a name of up to 48 bytes, upper-cased, or cut with "..." */

/** The chip's name: the active profile's name, else the HELLO host_name, else "COMPUTER"; ASCII letters upper-cased,
 *  every other byte kept. NULL or "" skips a source. */
void home_chip_name(const char *profile_name, const char *host_name, char *out, size_t n);
/** Width in px of s[0..n) as drawn (the chip's font and tracking). */
typedef int (*home_width_fn)(void *ctx, const char *s, size_t n);
/**
 * text, or its longest start (whole UTF-8 characters, trailing spaces dropped) followed by "...", whose width is at
 * most max_w; "..." alone if not even one character fits. Returns the width of what was written.
 */
int home_cut(const char *text, int max_w, home_width_fn width, void *ctx, char *out, size_t n);

/* ------------------------------------------------------------------------------------------------ date */
/** "THURSDAY 12 NOVEMBER" (the large date: English, upper case, no leading zero on the day). */
void home_date_long(const struct tm *t, char *buf, size_t n);
/** "THU 12 NOV" (the date line). */
void home_date_short(const struct tm *t, char *buf, size_t n);

#ifdef __cplusplus
}
#endif
