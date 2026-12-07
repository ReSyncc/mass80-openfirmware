/*
 * media on the device, the portable part (docs/contracts/media/README.md "On the device: the media widget",
 * channel.md): channel 8's STATE and its device rules, the elapsed time and its extrapolation, the widget's time and
 * bar arithmetic, COMMANDs and their toasts, the clean-up of /cache/media/ and dbg.media. No ESP-IDF, no LVGL: compiled
 * into the host tests (test_host/) with fake ops; media_esp.c gives the device's ops, media_widget.c draws.
 *
 * Tasks. The link task runs STATE (media_core_state), HELLO (media_core_hello), the tick (media_core_tick: link loss,
 * COMMAND sends), the COMMAND answers (media_core_answer) and the clean-ups; the LVGL task takes the published state
 * (media_core_take) and queues presses (media_core_press). What both see is behind ops->lock (a leaf: nothing is called
 * with it held but plain memory work).
 *
 * The cover (README "On the device"): a STATE is answered after its cover is loaded and its background checked, so
 * the form is settled before the LVGL task reads it. The cover goes into one of two image buffers: never into the one
 * the widget draws from (media_core_take pins it), and while a load runs the LVGL task takes nothing new.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "m80_cbor.h"

#ifdef __cplusplus
extern "C" {
#endif

#define MEDIA_CHAN 8
#define MEDIA_M_STATE 1
#define MEDIA_M_COMMAND 2

#define MEDIA_TITLE_MAX 128         /* bytes of UTF-8 (channel.md "STATE") */
#define MEDIA_ARTIST_MAX 128
#define MEDIA_SOURCE_MAX 24
#define MEDIA_APP_MAX 48
#define MEDIA_REASON_MAX 48         /* a COMMAND answer's reason */
#define MEDIA_RATE_MAX 8000
#define MEDIA_TS_WINDOW_MS 600000u  /* ts_ms older than this: the time since receipt */
#define MEDIA_CMD_INFLIGHT 4        /* COMMANDs in flight at most (a tap beyond does nothing) */
#define MEDIA_CMD_TIMEOUT_MS 5000u  /* no answer within: "<Label> failed: no reply" */
#define MEDIA_KEEP_STATES 16        /* the clean-up keeps the hashes of the last 16 states */
#define MEDIA_CACHE_HIGH 64         /* more files than this after a new track: trim ... */
#define MEDIA_CACHE_LOW 48          /* ... down to this */
#define MEDIA_COVER_SIDE 84
#define MEDIA_BG_SIDE 480
#define MEDIA_SEGMENTS 24           /* the progress bar (bar.md) */
#define MEDIA_HASH 32

typedef enum { MEDIA_FORM_ABSENT = 0, MEDIA_FORM_FULL, MEDIA_FORM_NO_ARTWORK, MEDIA_FORM_TRANSPORT } media_form_t;
typedef enum { MEDIA_CMD_PREVIOUS = 0, MEDIA_CMD_PLAY_PAUSE, MEDIA_CMD_NEXT, MEDIA_CMD_COUNT } media_cmd_t;
#define MEDIA_CAN_ALL 7u            /* bit (1 << media_cmd_t) per enabled button */

/** "full", "no_artwork", "transport", "absent". */
const char *media_form_name(int form);
/** "previous", "play_pause", "next". */
const char *media_cmd_name(int cmd);

/** One STATE as the device keeps it: only the keys its form uses (README "On the device"; channel.md "STATE"). */
typedef struct {
    uint8_t form;               /* media_form_t as received; an unknown text is absent */
    uint8_t shown;              /* the form drawn: no_artwork for a full one whose files are not usable */
    uint32_t track;             /* 0 when absent */
    int8_t playing;             /* -1 not given, 0, 1 */
    bool has_can;               /* false: no `can`, all three enabled */
    uint8_t can;                /* enabled buttons, bit (1 << media_cmd_t); MEDIA_CAN_ALL without `can` */
    bool has_title, has_artist, has_source, has_app;
    char title[MEDIA_TITLE_MAX + 1];
    char artist[MEDIA_ARTIST_MAX + 1];
    char source[MEDIA_SOURCE_MAX + 1];
    char app[MEDIA_APP_MAX + 1];
    bool has_dur;               /* dur_ms given (0 too) */
    bool has_ts;                /* ts_ms given; else the moment of receipt */
    uint64_t dur_ms, pos_ms, ts_ms;
    uint32_t rate;              /* thousandths, after its default and the cap */
    bool has_cover, has_bg;     /* full only */
    uint8_t cover[MEDIA_HASH], bg[MEDIA_HASH];
    bool cover_ok, bg_ok;       /* the cover loaded (84 x 84 fmt 0), the background checked (480 x 480 fmt 0) */
    int8_t cover_buf;           /* the image buffer holding the cover while shown full, else -1 */
    uint64_t rx_ms;             /* monotonic ms at receipt */
} media_state_t;

/** An empty (absent) state. */
void media_state_absent(media_state_t *s);

/** STATE's payload -> *out by the device rules of channel.md: 0, or M80_ERR_BAD_PAYLOAD with *bad the key (`form`,
 *  `track`, `title`, ...). out->shown is out->form (full until the files are checked), rx_ms 0, cover_buf -1. */
int media_state_parse(m80_cbor_item_t body, media_state_t *out, const char **bad);

/* ---- text rules ----------------------------------------------------------------------------------------- */
/** s[0..n) is valid UTF-8 (no overlong forms, surrogates or code points above U+10FFFF). */
bool media_utf8_valid(const char *s, size_t n);
/** The length of the longest prefix of valid UTF-8 s[0..n) of at most max bytes that ends at a character boundary. */
size_t media_utf8_cut(const char *s, size_t n, size_t max);

/* ---- the elapsed time (channel.md "Device rules": the elapsed time shown) --------------------------------- */
typedef struct {
    uint64_t mono_ms;           /* monotonic, since boot */
    uint64_t wall_ms;           /* the device's Unix time in ms (TIME_SET) */
    bool wall_valid;            /* appstate_time_valid() */
} media_clock_t;

/** The state has a position (full or no_artwork with dur_ms above 0): the progress row is drawn. */
bool media_has_position(const media_state_t *s);
/** min(dur_ms, pos_ms + delta * rate / 1000); delta = now - ts_ms in wall time while the clock is valid and the
 *  STATE carries ts_ms: 0 while ts_ms is in the future, the difference up to 600,000 ms, else (and without ts_ms or
 *  a valid clock) the time since receipt. 0 without a position. */
uint64_t media_elapsed_ms(const media_state_t *s, const media_clock_t *now);

/** What the elapsed box shows: it changes once a second while the rate is above 0 (with the floor of the elapsed
 *  seconds at a rate up to 1000; at most once per 1000 ms above it) and stops at the total. */
typedef struct {
    bool valid;
    uint64_t shown_s;           /* the elapsed seconds drawn */
    uint64_t shown_ms;          /* the elapsed ms they were computed from (the bar's value) */
    uint64_t at_ms;             /* monotonic ms of that update */
} media_ticker_t;
/** true when the box must change now (force: a new state or a fresh build always computes). */
bool media_ticker_step(media_ticker_t *t, const media_state_t *s, const media_clock_t *now, bool force);

/* ---- times and bar (media-widget.md "Anatomy", bar.md) --------------------------------------------------- */
typedef enum { MEDIA_TIME_M_SS = 0, MEDIA_TIME_MM_SS, MEDIA_TIME_H_MM_SS } media_time_pattern_t;
/** The total's pattern: M:SS under 10 min, MM:SS under 1 h, else H:MM:SS. */
media_time_pattern_t media_time_pattern(uint64_t dur_ms);
/** ms (floored to whole seconds) in pattern p: "1:42", "01:42", "1:01:42". */
void media_time_format(uint64_t ms, media_time_pattern_t p, char *out, size_t n);
/** The bar between the time boxes: 416 - 2 tw - 24 (never below 0). */
int media_bar_width(int tw);
/** bar.md's quantisation: round(num / den x n), halves up; at least 1 above 0, at most n - 1 below the full scale. */
int media_bar_lit(uint64_t num, uint64_t den, int n);
/** Segment k of n in a bar w wide: [x0, x1) (bar.md "Segmented", gap 4). */
void media_bar_segment(int k, int n, int w, int *x0, int *x1);
/** The solid bar's fill: round(num / den x w), at least h above 0, 0 at 0. */
int media_bar_fill(uint64_t num, uint64_t den, int w, int h);

/* ---- COMMAND answers (channel.md "COMMAND", device rules) ------------------------------------------------- */
/** "Previous", "Play" / "Pause" (by the glyph shown when tapped), "Next". */
const char *media_cmd_label(int cmd, bool pause_glyph);
/** The toast for the answer to a COMMAND, written to out, or NULL for none. kind: 1 RSP, 3 ERR, -1 no answer. */
const char *media_answer_toast(const char *label, int kind, const uint8_t *payload, size_t plen, char *out, size_t n);

/* ---- the device (one instance) ------------------------------------------------------------------------- */
typedef struct {
    void (*lock)(void);
    void (*unlock)(void);
    void (*now)(media_clock_t *c);
    bool (*linked)(void);
    /** Load /cache/media/<hex> as the cover into image buffer buf (0 or 1): a valid 84 x 84 fmt 0 image; false: not
     *  usable (the buffer may hold anything then). */
    bool (*cover_load)(const uint8_t sha[MEDIA_HASH], int buf);
    /** /cache/media/<hex> is a valid 480 x 480 fmt 0 image. */
    bool (*bg_check)(const uint8_t sha[MEDIA_HASH]);
    /** Send a COMMAND REQ (payload) with the timeout; the answer comes back through media_core_answer(slot, ...).
     *  < 0: not sent (no answer will come). */
    int (*request)(const uint8_t *payload, size_t n, uint32_t timeout_ms, int slot);
    void (*toast)(const char *text);
    /** Each regular file of /cache/media/ in directory order until fn returns false: how many were visited, or -1
     *  (no card, no folder). */
    int (*cache_scan)(bool (*fn)(void *ctx, const char *name), void *ctx);
    bool (*cache_remove)(const char *name);
} media_ops_t;

/** Start (again) with nothing: absent, no commands, no hashes kept; NULL ops = nothing is ever usable. */
void media_core_init(const media_ops_t *ops);

/* link task */
/** STATE: 0 (reply {}), or an M80_ERR_* with *bad naming the key; the previous state stays on an error. */
int media_core_state(m80_cbor_item_t body, const char **bad);
/** A HELLO (a new session, another computer): the state is discarded. */
void media_core_hello(void);
/** Every link tick: the state is discarded when the link is lost; queued COMMANDs are sent. */
void media_core_tick(void);
/** The answer to the COMMAND sent from `slot` (kind 1 RSP, 3 ERR, -1 none within 5 s). */
void media_core_answer(int slot, int kind, const uint8_t *payload, size_t plen);
/** At start (the card mounted, before the link): every file of /cache/media/ is deleted. Returns how many. */
int media_core_cache_clear(void);
/** After a STATE with a new track: more than 64 files -> the ones no state of the last 16 refers to are deleted, in
 *  directory order, until 48 remain. Returns how many were deleted. */
int media_core_cache_trim(void);
/** GET dbg.media (README "On the device"). */
void media_core_dbg(m80_cbor_writer_t *w);

/** The link task's current state (tests, diagnostics). */
const media_state_t *media_core_current(void);

/* LVGL task */
/** Copy the published state into *dst if it is newer than *gen and no STATE is being applied; the copy's cover
 *  buffer becomes the one the widget may draw from (pinned until the next copy with a cover). true when copied. */
bool media_core_take(media_state_t *dst, uint32_t *gen);
/** The buffer the widget may draw the cover from (-1: none yet). */
int media_core_pinned(void);
/** A tap on an enabled button: queue its COMMAND (sent by the next tick). false when four are in flight. */
bool media_core_press(media_cmd_t cmd, bool pause_glyph);

/** What the widget draws, for GET dbg.media_ui (the widget writes it, the link task reads it; under ops->lock). */
typedef struct {
    bool built, on_image, cover_image, has_pos, pause_glyph;
    bool background;            /* background() names a file: bg (the taken state's, while it is shown full) */
    uint8_t bg[MEDIA_HASH];
    uint8_t shown, enabled;     /* enabled: buttons, bit (1 << media_cmd_t) */
    int8_t pressed;             /* the button held, -1 none */
    uint32_t track;
    int tw, bar_w, lit, fill;
    char title[MEDIA_TITLE_MAX + 1], artist[MEDIA_ARTIST_MAX + 1], source[MEDIA_SOURCE_MAX + 1];
    char app[MEDIA_APP_MAX + 1], elapsed[24], total[24];
    uint32_t builds, releases, refreshes, gen;
} media_ui_diag_t;
void media_core_ui_diag_set(const media_ui_diag_t *d);
void media_core_ui_dbg(m80_cbor_writer_t *w);

#ifdef __cplusplus
}
#endif
