/*
 * sound on the device, the portable part (docs/contracts/sound/README.md "On the keyboard", channel.md): channel 9's
 * STATE and its device rules, the session (HELLO, link loss), the three requests with their rate limit and 1 s
 * confirmation (the reference model is `Keyboard` in docs/contracts/sound/fixtures/gen_fixtures.py), the toasts, the
 * level bar's decision, what the entry point, the panel and the level bar draw, the slider's arithmetic and dbg.sound.
 * No ESP-IDF, no LVGL: compiled into the host tests (test_host/) with fake ops; sound_esp.c gives the device's ops,
 * sound_ui.c and sound_hud.c draw.
 *
 * Tasks. The link task runs STATE (sound_core_state), HELLO (sound_core_hello), the tick (sound_core_tick: link
 * loss, the 1 s timeouts, the sends) and the answers (sound_core_answer); the LVGL task reads a copy of the state
 * (sound_core_view) and reports the finger and the taps (sound_core_down / _move / _up / _tap). What both see is behind
 * ops->lock (a leaf: nothing is called with it held but plain memory work; ops->request and ops->toast are called
 * after it is released).
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "m80_cbor.h"

#ifdef __cplusplus
extern "C" {
#endif

#define SOUND_CHAN 9
#define SOUND_M_STATE 1
#define SOUND_M_SET_VOLUME 2
#define SOUND_M_SET_MUTE 3
#define SOUND_M_SET_MIC_MUTE 4

#define SOUND_NAME_MAX 64           /* bytes of UTF-8 (channel.md "STATE") */
#define SOUND_REASON_MAX 48         /* an answer's reason */
#define SOUND_TIMEOUT_MS 1000u      /* no answer within: "<Label> failed: no reply" (decision S17) */
#define SOUND_HUD_MS 2000u          /* the level bar's hold after the last change (motion.hud) */
#define SOUND_TOAST_MAX 96

#define SOUND_PANEL_H 200           /* the output block and the microphone row */
#define SOUND_PANEL_ROWS_H 272      /* with one further row */
#define SOUND_SEGMENTS 24           /* bar.md */
#define SOUND_BAND_W 348            /* the output slider's band and bar (sound-panel.md) */

/* ---- the state (channel.md "STATE"): absent keys as -1 / false --------------------------------------------- */
typedef struct {
    bool on;
    bool hud;
    bool has_name;              /* false: no output device */
    char name[SOUND_NAME_MAX + 1];
    int16_t vol;                /* 0-100, -1 absent (no volume control) */
    int8_t muted;               /* 0 / 1, -1 absent (no mute control) */
    bool mic;                   /* a microphone */
    int8_t mic_muted;           /* -1 absent (no mute control, or no microphone) */
    int8_t mic_use;             /* -1 absent (cannot tell, or no microphone) */
} sound_state_t;

/** The state of a discarded session (and of {"on": false}). */
void sound_state_off(sound_state_t *s);

/** STATE's payload -> *out by the device rules of channel.md: 0, or M80_ERR_BAD_PAYLOAD with *bad the key ("on",
 *  "hud", "name", "vol", "muted", "mic", "mic_muted", "mic_use"). With `on` false every other key is ignored; with
 *  `mic` false or absent mic_muted and mic_use are. */
int sound_state_parse(m80_cbor_item_t body, sound_state_t *out, const char **bad);

/* ---- text rules ----------------------------------------------------------------------------------------- */
/** s[0..n) is valid UTF-8 (no overlong forms, surrogates or code points above U+10FFFF). */
bool sound_utf8_valid(const char *s, size_t n);
/** The length of the longest prefix of valid UTF-8 s[0..n) of at most max bytes that ends at a character boundary. */
size_t sound_utf8_cut(const char *s, size_t n, size_t max);

/* ---- what is drawn (fixtures/present.json, sound-entry.md, sound-panel.md) -------------------------------- */
/** Colour roles; the drawing code maps each to a theme token or, on an image, to the on-image set. */
typedef enum { SOUND_INK_TEXT = 0, SOUND_INK_TEXT_2, SOUND_INK_MUTED, SOUND_INK_WARN } sound_ink_t;

typedef struct {
    bool visible;               /* the entry point is shown (a STATE of this session applied, `on` true) */
    const char *speaker;        /* "volu" / "volx" */
    const char *mic;            /* "mic" / "micoff" / NULL (only while an app uses the microphone) */
    sound_ink_t speaker_ink, mic_ink;
    /* the panel's output block */
    const char *name;           /* NULL: no output device */
    char value[8];              /* "62%", "MUTED", "—" */
    bool value_mono;            /* "MUTED": type.mono-s on the label's baseline (else type.num-m) */
    sound_ink_t value_ink;
    bool slider;                /* a volume control: the slider band (else the no-volume line) */
    int level;                  /* the thumb's value, 0-100 */
    bool lit_off;               /* muted: the lit part in off (on an image image.muted) */
    bool mute_enabled;          /* a mute control: the button is a target */
    const char *mute_glyph;     /* "volu" / "volx" */
    /* the microphone row (the design's microphone table, D-S6) */
    const char *mic_glyph;      /* "mic" / "micoff" */
    sound_ink_t mic_glyph_ink;
    const char *mic_title;      /* "Microphone" / "No microphone" */
    const char *mic_status;     /* NULL: no status line */
    sound_ink_t mic_status_ink;
    const char *mic_button;     /* "MUTE" / "UNMUTE" / NULL: no pill, no target */
    bool mic_in_use;
} sound_look_t;

/** What the keyboard draws for: on (a STATE of this session applied and on), the output name (NULL: none), the
 *  thumb's value (-1: no volume control), the computer's mute (-1: no mute control), mic, its mute (-1), in use
 *  (-1). */
void sound_look(bool on, const char *name, int vol, int muted, bool mic, int mic_muted, int mic_use, sound_look_t *out);

/* ---- the level bar (README "The level bar", level-bar.md; fixtures/level_bar.json) ----------------------- */
typedef enum { SOUND_DISPLAY_ON = 0, SOUND_DISPLAY_DIM, SOUND_DISPLAY_OFF, SOUND_DISPLAY_AMBIENT } sound_display_t;
typedef struct {
    bool panel_open;
    uint8_t display;            /* sound_display_t */
    bool pager_started;         /* the start-up screen is gone (the `screen` UI text is not empty) */
} sound_lb_ctx_t;

typedef struct {
    const char *glyph;          /* "volu" / "volx" */
    bool bar;                   /* false: the track only (no volume control) */
    int level;
    bool lit_off;
    char value[8];              /* "62%", "MUTED", "—" */
} sound_lb_t;

/** A STATE `now` after `prev` (the previous STATE of the same session; NULL: none) shows or updates the level bar:
 *  true and *out what it shows. */
bool sound_level_bar(const sound_state_t *prev, const sound_state_t *now, const sound_lb_ctx_t *ctx, sound_lb_t *out);

/* ---- the slider and the bar (slider.md, bar.md) ---------------------------------------------------------- */
/** The value a finger at x (from the bar's left edge) of a bar w wide chooses: round(x / w x 100), 0-100. */
int sound_slider_value(int x, int w);
/** bar.md's quantisation of v percent: round(v / 100 x n), halves up; at least 1 above 0, at most n - 1 below 100. */
int sound_bar_lit(int v, int n);
/** Segment k of n in a bar w wide: [x0, x1) (bar.md "Segmented", gap 4). */
void sound_bar_segment(int k, int n, int w, int *x0, int *x1);
/** The solid bar's fill for v percent: round(v / 100 x w), at least h above 0, 0 at 0. */
int sound_bar_fill(int v, int w, int h);
/** The thumb's centre on a bar w wide (slider.md): segmented, the middle of the gap after the last lit segment;
 *  solid, the fill end; clamped to 6 px from each end. */
int sound_thumb_x(int v, int w, bool solid);

/* ---- the device (one instance) ------------------------------------------------------------------------- */
enum { SOUND_CTL_VOL = 0, SOUND_CTL_MUTED, SOUND_CTL_MIC_MUTED, SOUND_CTL_COUNT };

typedef struct {
    void (*lock)(void);
    void (*unlock)(void);
    uint32_t (*now_ms)(void);   /* monotonic */
    bool (*linked)(void);
    /** Send a SET_* REQ (payload) with the timeout; the answer comes back through sound_core_answer(token, ...).
     *  < 0: not sent (no answer will come). */
    int (*request)(uint16_t method, const uint8_t *payload, size_t n, uint32_t timeout_ms, uint32_t token);
    void (*toast)(const char *text);
    /** The level bar's context, read at a STATE (link task). NULL: the panel closed, the display on, started. */
    void (*lb_ctx)(sound_lb_ctx_t *ctx);
} sound_ops_t;

/** Start (again) with nothing: the state discarded, nothing waiting or in flight, counters 0; NULL ops = no link. */
void sound_core_init(const sound_ops_t *ops);

/* link task */
/** STATE: 0 (reply {}), or an M80_ERR_* with *bad naming the key; the previous state stays on an error. */
int sound_core_state(m80_cbor_item_t body, const char **bad);
/** A HELLO (a new session, another computer): the state is discarded, what waits dropped, answers ignored. */
void sound_core_hello(void);
/** Every link tick: the link lost discards the state; a request unanswered for 1 s fails ("no reply"); waiting
 *  values are sent (per method at most one in flight). */
void sound_core_tick(void);
/** The answer to the request sent with `token` (kind 1 RSP, 3 ERR, -1 none in time). */
void sound_core_answer(uint32_t token, int kind, const uint8_t *payload, size_t plen);

/* LVGL task (any task: under the lock) */
/** The finger on the volume band: down at v, moved to v, lifted. */
void sound_core_down(int v);
void sound_core_move(int v);
void sound_core_up(void);
/** A tap on the output's mute button (SOUND_CTL_MUTED) or the microphone's pill (SOUND_CTL_MIC_MUTED). */
void sound_core_tap(int ctl);

/** A copy of what the drawing code needs. */
typedef struct {
    uint32_t gen;               /* changes with anything below */
    uint32_t session;           /* changes at every HELLO and link loss */
    bool applied;               /* a STATE of this session was applied */
    sound_state_t st;           /* the last STATE applied (off when discarded) */
    int vol_shown;              /* the thumb: the finger's, the requested or the computer's value; -1 none */
    int vol, muted, mic_muted;  /* the computer's last word (STATE or an ok answer); -1 none */
    bool held;                  /* a finger is on the volume band */
    /* the level bar */
    bool lb_on;                 /* shown or updated by a STATE ... */
    uint32_t lb_until;          /* ... until this monotonic ms */
    uint32_t lb_gen;            /* changes at every show or update */
    sound_lb_t lb;
} sound_view_t;
void sound_core_view(sound_view_t *v);
/** The level bar leaves (a toast took the box). */
void sound_core_lb_leave(void);

/** The look of the view (sound_look over the computer's word and the thumb). */
void sound_view_look(const sound_view_t *v, sound_look_t *out);

/** What the drawing code reports for dbg.sound (LVGL task). */
typedef struct {
    bool panel;                 /* the panel is open (Home's or dbg.sound's) */
    char row[32];               /* the further row shown, "" none */
    char level_bar[8];          /* the level bar's value while shown, "" none */
} sound_ui_diag_t;
void sound_core_ui_diag_set(const sound_ui_diag_t *d);

/** GET dbg.sound (README "Diagnostics and test hooks"). */
void sound_core_dbg(m80_cbor_writer_t *w);

/** The request logic as the reference model sees it (tests): `shown` vol and the computer's muted / mic_muted. */
void sound_core_shown(int *vol, int *muted, int *mic_muted);

#ifdef __cplusplus
}
#endif
