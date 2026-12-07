/*
 * deck (firmware side of docs/contracts/deck, "Quick Actions"): the portable parts, shared by the component's sources
 * and its host tests (test_host/). No ESP-IDF and no LVGL here.
 *
 *   deck_section.c   the deck.cbor decoder with every fallback of "Device behaviour when reading the section"
 *   deck_geom.c      the grid geometry ("Grid geometry", fixtures/grid.json) and hit testing
 *   deck_image.c     icon files ("Icons", the theme contract's "Image files"): header check, loading, tint colour
 *   deck_text.c      UTF-8 cuts, upper case, the toast texts (words: deck_strings.h), label ellipsis
 *   deck_msg.c       channel 5 payloads: STATE_SET / ACK / PAGE decode, INPUT / PAGE encode, dbg.deck_act parse
 *   deck_core.c      what the Deck keeps and decides: the active layout, live state, the page stack, views, presses
 *                    and their acknowledgements, flashes, toasts, PAGE, dbg.deck -- every side effect behind deck_ops_t
 *   deck_gc.c        the icon cache clean-up (/cache/icons/) as a state machine: the reading in bounded steps on the
 *                    deck worker task, the removals in bounded steps on the link task; every file access behind
 *                    deck_fs_t
 *   deck_icons.c     the icon files the page draws, kept in PSRAM (LRU within a byte budget; the LVGL task's) and
 *                    loaded by the deck worker task off the LVGL lock (the hand-off between the two)
 *
 * Device glue (not host-compiled): deck_esp.c (the ops: lock, the INPUT / PAGE sender task, toast, card; the deck
 * worker task; PROFILE_SECTION, channel 5, the tick, dbg.deck, dbg.deck_act, dbg.deck_io), deck_screen.c (the Quick
 * Actions page, LVGL), deck_glyphs.c (generated chrome glyphs).
 *
 * Tasks (deck_esp.c): the link task (priority 5: activations, channel 5, the tick, the clean-up's removals), the LVGL
 * task (4: the page, touches), "deck_tx" (5: sends INPUT and PAGE; the only deck code that may block on the link) and
 * "deck_io" (2: icon loads first, then the clean-up's reading). No card access on the LVGL task; no card reading on
 * the link task beyond the clean-up's bounded removal steps and dbg.deck_act's test hook.
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "m80_cbor.h"
#include "m80_link.h"
#include "profile.h"
#include "ui_tokens.h"

#ifdef __cplusplus
extern "C" {
#endif

#define DECK_SECTION_NAME "deck"
#define DECK_SECTION_MAX 262144       /* bytes of deck.cbor (contract "Profile section deck.cbor", decision A) */
#define DECK_SECTION_ORDER 200        /* after theme's 100: a profile's theme is in place when its layout is drawn */
#define DECK_CHAN 5
enum { DECK_M_LAYOUT_SET_RETIRED = 1, DECK_M_STATE_SET = 2, DECK_M_INPUT = 3, DECK_M_PAGE = 4, DECK_M_ACK = 5 };

#define DECK_MAX_PAGES 16
#define DECK_PAGE_BUTTONS 36
#define DECK_MAX_BUTTONS (DECK_MAX_PAGES * DECK_PAGE_BUTTONS)
#define DECK_ID_MAX 32                /* bytes of a page or button id */
#define DECK_LABEL_MAX 48             /* bytes of a label (layout or STATE_SET) */
#define DECK_BADGE_MAX 8              /* bytes of a STATE_SET badge kept */
#define DECK_BADGE_SHOWN 3            /* characters of the badge drawn */
#define DECK_REASON_MAX 48            /* bytes of an ACK reason used */
#define DECK_TOAST_MAX 96             /* bytes of a toast text, NUL included (sd_toast keeps 95) */
#define DECK_STACK_MAX 16             /* open pages kept, the root included */
#define DECK_WAIT_MAX 8               /* run events awaiting their ACK */
#define DECK_LONG_MS 500              /* held this long inside the tile: INPUT long */
#define DECK_NO_REPLY_MS 5000         /* no ACK this long after the run event: "no reply" */
#define DECK_FLASH_MS UI_MOTION_FLASH_MS
#define DECK_SHA_LEN 32
#define DECK_ICONS_DIR "/cache/icons"
#define DECK_GRID_X 16                /* the grid area: 448 x 448 at (16, 16) */
#define DECK_GRID_W 448

/* ------------------------------------------------------------------------------------------------ the section */

typedef enum {
    DECK_WHY_NONE = 0,       /* a layout is active */
    DECK_WHY_NEUTRAL,        /* the neutral profile is active */
    DECK_WHY_NO_SECTION,     /* the active host profile has no deck.cbor */
    DECK_WHY_UNREADABLE,     /* larger than the limit, or a read error */
    DECK_WHY_MALFORMED,      /* not CBOR, not a map, v absent / not a uint, no usable page */
    DECK_WHY_VERSION,        /* v is a uint other than 1 */
} deck_why_t;

typedef enum { DECK_KIND_PUSH = 0, DECK_KIND_TOGGLE, DECK_KIND_FOLDER } deck_kind_t;

typedef struct {
    char id[DECK_ID_MAX + 1];
    uint8_t x, y, w, h;               /* top-left cell and span */
    uint8_t kind;                     /* deck_kind_t (an unknown kind text: PUSH) */
    uint8_t hue;                      /* 0-8 */
    bool fill;
    bool has_icon, has_bg, has_fg;
    uint32_t bg, fg;                  /* 0xRRGGBB */
    uint8_t icon[DECK_SHA_LEN];
    char label[DECK_LABEL_MAX + 1];   /* "" = no label */
    int8_t target;                    /* folders: the page index it opens; -1 = none (a tap does nothing) */
} deck_button_t;

typedef struct {
    char id[DECK_ID_MAX + 1];
    uint8_t cols, rows;
    uint16_t first;                   /* index of its first button in deck_layout_t.buttons */
    uint8_t n;                        /* its buttons, in (y, x) order */
} deck_page_t;

typedef struct {
    uint8_t why;                      /* deck_why_t: NONE = a layout; the rest is zero then */
    uint8_t n_pages;                  /* pages[0] is the Quick Actions page, the others folder pages */
    uint16_t n_buttons;
    deck_page_t pages[DECK_MAX_PAGES];
    deck_button_t buttons[DECK_MAX_BUTTONS];
} deck_layout_t;

/** Decode a whole deck.cbor of len bytes (data may be NULL for len 0) into out (zeroed first, so two decodes of the
 *  same content compare equal with memcmp). Never fails: out->why tells whether there is a layout. */
void deck_section_decode(const uint8_t *data, size_t len, deck_layout_t *out);
/** The profile component's hand-over: NONE -> neutral, ABSENT -> no_section, TOO_LARGE / UNREADABLE -> unreadable,
 *  PRESENT -> deck_section_decode. */
void deck_section_from(const profile_section_data_t *d, deck_layout_t *out);
/** [A-Za-z0-9_-]{1,32} */
bool deck_id_ok(const char *s, size_t n);
const char *deck_why_name(uint8_t why); /* NULL for NONE, else "neutral", "no_section", ... */

/* ------------------------------------------------------------------------------------------------ geometry */

typedef struct { int16_t gap, cell, offset; } deck_axis_t;
typedef struct { int16_t x, y, w, h; } deck_rect_t;
typedef struct {
    deck_rect_t body;                 /* screen coordinates, the span included */
    int16_t gx, gy, g;                /* the glyph box: top-left and side */
    bool label;                       /* a label line is drawn (both cell sides >= 80) */
    int16_t ly, lh, lmax;             /* the label line: top, height 20, width at most cell - 16 */
} deck_box_t;

void deck_axis(int n, deck_axis_t *out);
/** The nearest even integer to 0.34 x side. */
int deck_glyph_side(int side);
/** The tile at cell (x, y) spanning w x h on a cols x rows page. */
void deck_tile_box(int cols, int rows, int x, int y, int w, int h, deck_box_t *out);

/* ------------------------------------------------------------------------------------------------ icon files */

#define DECK_IMAGE_HEADER 12
typedef struct { uint16_t w, h; uint8_t fmt; } deck_image_t;  /* fmt 0 RGB565, 1 RGB565 + A8, 2 A8 */

/** Check an image file from its first hdr_len bytes and its length: magic "M80I", w and h 1-480, fmt 0-2 and the
 *  exact length. False: counts as no icon. */
bool deck_image_check(const uint8_t *hdr, size_t hdr_len, uint64_t file_len, deck_image_t *out);
/** Pixel (x, y) of a whole checked file: *rgb888 (RGB565 expanded by bit replication; 0 for fmt 2) and *alpha (255
 *  for fmt 0). False if out of range. */
bool deck_image_pixel(const uint8_t *file, size_t len, const deck_image_t *im, unsigned x, unsigned y,
                      uint32_t *rgb888, uint8_t *alpha);
/** "/cache/icons/<hh>/<hex>" for sha into out (81 bytes with the NUL). */
void deck_icon_path(char *out, size_t n, const uint8_t sha[DECK_SHA_LEN]);

/* ------------------------------------------------------------------------------------------------ text */

/** The length of s[0..n) cut to at most max bytes at a UTF-8 character boundary. */
size_t deck_utf8_cut(const char *s, size_t n, size_t max);
/** Copy src (n bytes) cut to max bytes at a character boundary into dst (max + 1 bytes), NUL-terminated. */
void deck_copy_cut(char *dst, const char *src, size_t n, size_t max);
/** The first `chars` UTF-8 characters of s into dst (dst_n bytes), NUL-terminated. */
void deck_first_chars(char *dst, size_t dst_n, const char *s, unsigned chars);
/** s with ASCII a-z upper-cased into dst (dst_n bytes). */
void deck_upper(char *dst, size_t dst_n, const char *s);

typedef enum { DECK_TOAST_FINISHED = 0, DECK_TOAST_FAILED, DECK_TOAST_INFO } deck_toast_kind_t; /* sd_toast_kind_t */
typedef enum { DECK_TEXT_FINISHED = 0, DECK_TEXT_FAILED, DECK_TEXT_NEEDS_COMPUTER } deck_text_t;
/** The toast text for `label` as shown ("" -> DECK_STR_NO_LABEL): FINISHED "<Label> finished", FAILED "<Label>
 *  failed: <reason>" or, with reason NULL, "<Label> failed", NEEDS_COMPUTER "<Label> needs the computer"; cut to
 *  DECK_TOAST_MAX - 1 bytes at a character boundary. */
void deck_toast_text(char out[DECK_TOAST_MAX], deck_text_t t, const char *label, const char *reason);

/** Width of text[0..n) in px as drawn (the font's advances plus tracking), for deck_ellipsis. */
typedef int (*deck_width_fn)(void *ctx, const char *text, size_t n);
/** text cut to fit max_w px: text itself when it fits, else the longest prefix (at a character boundary) followed by
 *  "..." that fits ("..." alone when nothing else does). out: DECK_LABEL_MAX + 4 bytes. */
void deck_ellipsis(char *out, size_t out_n, const char *text, int max_w, deck_width_fn width, void *ctx);

/* ------------------------------------------------------------------------------------------------ channel 5 */

typedef enum { DECK_EV_DOWN = 0, DECK_EV_UP, DECK_EV_LONG, DECK_EV_CANCEL } deck_ev_t;
const char *deck_ev_name(deck_ev_t ev);

enum { DECK_LIVE_ON = 1, DECK_LIVE_LABEL = 2, DECK_LIVE_ICON = 4, DECK_LIVE_HUE = 8, DECK_LIVE_BADGE = 16,
       DECK_LIVE_PROGRESS = 32 };

typedef struct {
    char button[DECK_ID_MAX + 1];
    uint8_t keys;                     /* DECK_LIVE_*: present with a value or null */
    uint8_t nulls;                    /* DECK_LIVE_*: present as null (back to the layout's value) */
    bool on;
    uint8_t hue;                      /* above 8 already 0 */
    uint8_t progress;                 /* above 100 already 100 */
    uint8_t icon[DECK_SHA_LEN];
    char label[DECK_LABEL_MAX + 1];   /* cut to 48 bytes */
    char badge[DECK_BADGE_MAX + 1];   /* cut to 8 bytes; "" hides it like null */
} deck_state_msg_t;

typedef struct {
    char button[DECK_ID_MAX + 1];
    uint64_t press;
    bool ok, running, has_reason;
    char reason[DECK_REASON_MAX + 1]; /* cut to 48 bytes */
} deck_ack_msg_t;

/** STATE_SET / ACK / PAGE bodies; false = dropped (a required key missing, an id outside the rule, ...). A key of a
 *  wrong type is treated as absent. */
bool deck_msg_state_set(m80_cbor_item_t body, deck_state_msg_t *out);
bool deck_msg_ack(m80_cbor_item_t body, deck_ack_msg_t *out);
bool deck_msg_page(m80_cbor_item_t body, char page[DECK_ID_MAX + 1]);
/** INPUT / PAGE payloads (canonical CBOR); the encoded length, or -1. */
int deck_msg_input(uint8_t *buf, size_t cap, const char *page, const char *button, deck_ev_t ev, uint32_t t_ms,
                   uint32_t press);
int deck_msg_page_encode(uint8_t *buf, size_t cap, const char *page);

/** The channel 5 handler (M80_CHANNEL; link task): every host REQ is ERR 1 "unknown method"; STATE_SET, ACK and PAGE
 *  EVTs go to the core, every other EVT is dropped. ctx: a deck_chan_ctx_t (the clock). */
typedef struct { uint32_t (*now_ms)(void); } deck_chan_ctx_t;
int deck_chan_handler(void *ctx, const m80_msg_t *m, m80_reply_t *r);

/** dbg.deck_act: {"source": "neutral" | "cache" | "sync", "path": text | null} (*gc false) or {"gc": true} (*gc true).
 *  Returns 0, or M80_ERR_BAD_PAYLOAD with *bad naming the key. path "" and *has_path false for null / no path. */
int deck_act_parse(m80_cbor_item_t value, bool *gc, profile_source_t *src, char *path, size_t path_n, bool *has_path,
                   const char **bad);

/* ------------------------------------------------------------------------------------------------ looks */

typedef enum {
    DECK_LOOK_IDLE = 0, DECK_LOOK_PRESSED, DECK_LOOK_LONG, DECK_LOOK_ON, DECK_LOOK_OFF, DECK_LOOK_BACK,
    DECK_LOOK_ACK_OK, DECK_LOOK_ACK_FAILED, DECK_LOOK_UNAVAILABLE, DECK_LOOK_CUSTOM, DECK_LOOK_COUNT
} deck_look_t;
const char *deck_look_name(uint8_t look);

typedef enum { DECK_TILE_PUSH = 0, DECK_TILE_TOGGLE, DECK_TILE_FOLDER, DECK_TILE_BACK } deck_tile_kind_t;
const char *deck_tile_kind_name(uint8_t kind);

typedef enum { DECK_COLOR_NONE = 0, DECK_COLOR_TOKEN, DECK_COLOR_RGB } deck_color_kind_t;
typedef struct { uint8_t kind; uint32_t v; } deck_color_t; /* v: a ui_token_t, or 0xRRGGBB */

typedef enum { DECK_GLYPH_ICON = 0, DECK_GLYPH_NONE, DECK_GLYPH_CHECK, DECK_GLYPH_X, DECK_GLYPH_BACK } deck_glyph_t;

/** What a tile in a look draws (design/components/keyboard/tile.md "States", "Layers"). */
typedef struct {
    deck_color_t body, rim;           /* rim NONE: no rim */
    deck_color_t content;             /* the glyph and an fmt 2 icon's tint */
    deck_color_t label;
    uint8_t glyph;                    /* deck_glyph_t: the icon (if any), nothing, or a chrome glyph */
    bool ring;                        /* the long-press ring, 3 px wide, 3 px outside the body, color.text */
    bool image;                       /* a full-colour (fmt 0 / 1) icon or fill image is drawn */
    bool badge, progress;             /* the layers may show (when set) */
    deck_color_t track, bar;          /* progress track and fill */
} deck_paint_t;

/** The paint of a tile: look, tile kind, hue 0-8, own colours (has_bg/bg, has_fg/fg) and the theme's tile style
 *  (ui_tile_style_t). */
void deck_paint(uint8_t look, uint8_t kind, uint8_t hue, bool has_bg, uint32_t bg, bool has_fg, uint32_t fg,
                uint8_t tile_style, deck_paint_t *out);
/** An own colour (0xRRGGBB) as RGB565 by the theme contract's snap formula (rounding, as the service renders icons and
 *  as theme colours resolve), so bg / fg draw the colour nearest to what was asked. */
uint16_t deck_rgb565(uint32_t rgb);
/** Hue h part p (0 hue, 1 fill, 2 edge, 3 on); 0 or above 8 = the neutral aliases. */
ui_token_t deck_hue_tk(uint8_t h, int p);

/* ------------------------------------------------------------------------------------------------ the core */

typedef enum { DECK_VIEW_GRID = 0, DECK_VIEW_NO_COMPUTER, DECK_VIEW_NO_LAYOUT } deck_view_t;
const char *deck_view_name(uint8_t view);

typedef enum { DECK_ICON_NONE = 0, DECK_ICON_GLYPH, DECK_ICON_IMAGE, DECK_ICON_FILL, DECK_ICON_MISSING } deck_icon_state_t;
const char *deck_icon_state_name(uint8_t st);

/*
 * Every side effect of the core. Any member may be NULL (a no-op; send_input and send_page then count as sent).
 * deck_esp.c installs the device's at boot; the host tests install fakes. The core calls them with its lock held: they
 * must not call back into the core and must never block (the device's send_input and send_page only queue the
 * message for the "deck_tx" task, which may wait for the link).
 */
typedef struct {
    void (*lock)(void *ctx);
    void (*unlock)(void *ctx);
    /** Queue INPUT; false if it could not be queued (the queue is full). The core then sends nothing more of that press
     *  (the host sees a prefix of its events), and its run event, if it comes, waits for its ACK as usual: with none
     *  in 5 s the tile gives the failed flash and "<Label> failed: no reply" (README "Feedback on the keyboard"). */
    bool (*send_input)(void *ctx, const char *page, const char *button, deck_ev_t ev, uint32_t t_ms, uint32_t press);
    /** Queue PAGE; false if it could not be queued: the PAGE stays owed and is offered again at the next link tick. */
    bool (*send_page)(void *ctx, const char *page);
    void (*toast)(void *ctx, deck_toast_kind_t kind, const char *text);
    void *(*alloc)(size_t n);         /* the layouts and per-button state (~200 KB): NULL = malloc */
    void (*free)(void *p);
    void *ctx;
} deck_ops_t;

/** A tile of the page shown, as drawn now. */
typedef struct {
    int16_t button;                   /* index in the layout's buttons, -1 for Back */
    uint8_t kind;                     /* deck_tile_kind_t */
    uint8_t look;                     /* deck_look_t */
    uint8_t x, y, w, h;
    uint8_t hue;                      /* live or layout */
    bool fill, has_bg, has_fg;
    bool has_icon, has_alt;           /* icon: the live one if set, else the layout's; alt: the layout's, used when
                                         the live icon's file is missing or invalid */
    uint32_t bg, fg;
    uint8_t icon[DECK_SHA_LEN], alt[DECK_SHA_LEN];
    char id[DECK_ID_MAX + 1];         /* "" for Back */
    char label[DECK_LABEL_MAX + 1];   /* as shown (live or layout, not upper-cased); Back: DECK_STR_BACK */
    char badge[4 * DECK_BADGE_SHOWN + 1]; /* its first 3 characters, "" = none */
    int16_t progress;                 /* 0-100, -1 none (push tiles only) */
} deck_tile_t;

#define DECK_TILES_MAX (DECK_PAGE_BUTTONS + 1)
typedef struct {
    uint32_t layout_gen;              /* bumps for a new layout or a change of the page shown: one full repaint */
    uint8_t view;                     /* deck_view_t */
    bool attached;
    bool folder;                      /* the page shown is a folder page: the pager must not scroll */
    uint8_t cols, rows;
    uint8_t n;
    deck_tile_t tiles[DECK_TILES_MAX];/* the page shown, Back first, then (y, x) order */
} deck_frame_t;

/** Install ops (NULL: none) and allocate; then the power-on state (no layout, nothing attached). Boot, host tests. */
void deck_core_init(const deck_ops_t *ops);
/** Back to the power-on state, keeping ops (host tests). */
void deck_core_reset(void);

/** The PROFILE_SECTION on_activate (and dbg.deck_act). now: uptime ms. */
void deck_core_on_activate(const profile_activation_t *a, const profile_section_data_t *d, uint32_t now);
/** The link counts as attached (appstate_linked()); sends a due PAGE once attached. Link task, every tick. */
void deck_core_set_attached(bool attached, uint32_t now);
/** Long presses, flash ends, "no reply" timeouts. */
void deck_core_tick(uint32_t now);
/** Channel 5 EVTs from the host. */
void deck_core_state_set(const deck_state_msg_t *m);
void deck_core_ack(const deck_ack_msg_t *m, uint32_t now);
void deck_core_host_page(const char *page, uint32_t now);
/** Touch on the Deck page, screen coordinates (the page's own, before any display offset). */
void deck_core_touch_down(int x, int y, uint32_t now);
void deck_core_touch_move(int x, int y, uint32_t now);
void deck_core_touch_up(int x, int y, uint32_t now);
/** The press ends without a release inside: the pager started to scroll, or the press was lost. */
void deck_core_touch_cancel(uint32_t now);
/** The icon state a tile is drawn with (the screen, after loading its file); dbg.deck reports it. */
void deck_core_set_icon_state(int button, uint8_t st);
/** Files the clean-up removed. */
void deck_core_count_removed(uint32_t n);

/** INPUT events the ops could not queue, and the presses they belonged to (since boot; dbg.deck_io). */
void deck_core_lost(uint32_t *inputs, uint32_t *presses);

/** Bumps on every change of what the page shows (the screen polls it). */
uint32_t deck_core_rev(void);
/** The page shown as drawn now. */
void deck_core_frame(deck_frame_t *f);
/** dbg.deck's value (one map). */
void deck_core_dbg(m80_cbor_writer_t *w);
/** The active layout (read-only; for tests and the clean-up's own section, under no lock: tests only). */
const deck_layout_t *deck_core_layout(void);

/* ------------------------------------------------------------------------------------------------ files */

#define DECK_NAME_MAX 80              /* a listed name, NUL included */
typedef struct { char name[DECK_NAME_MAX]; bool dir; } deck_dirent_t;

enum { DECK_FS_ABSENT = -1, DECK_FS_ERROR = -2 };

/*
 * The card, paths from its root ("/cache/icons/ab/ab12..."). Any member may be NULL (absent / nothing / false). Every
 * call is one short card operation, so a task that waits for the card's lock (FatFs serialises a volume) waits for one
 * of them at most.
 */
typedef struct {
    /** Open a regular file for reading (one path walk): a handle and its size, or NULL with *err DECK_FS_ABSENT (no such
     *  file) or DECK_FS_ERROR (a directory, an I/O error). */
    void *(*open)(void *ctx, const char *path, long *size, int *err);
    /** Up to n bytes from the current position: the count read (0 at the end of the file), or -1 on an error. */
    long (*read)(void *ctx, void *f, uint8_t *buf, size_t n);
    void (*close)(void *ctx, void *f);
    /** A directory in one pass (linear: each entry is read once): opendir NULL with *err DECK_FS_ABSENT or
     *  DECK_FS_ERROR; readdir 1 (the next entry in *out), 0 at the end, -1 on an error. Names that do not fit
     *  DECK_NAME_MAX, "." and ".." are not listed. */
    void *(*opendir)(void *ctx, const char *dir, int *err);
    int (*readdir)(void *ctx, void *d, deck_dirent_t *out);
    void (*closedir)(void *ctx, void *d);
    bool (*remove)(void *ctx, const char *path);
    bool (*rmdir)(void *ctx, const char *path);
    void *(*alloc)(size_t n);         /* file buffers (icons, sections): NULL = malloc */
    void (*free)(void *p);
    size_t chunk;                     /* bytes per read call (the device: 32 KiB, the card's lock is released between
                                         them); 0 = the whole rest of the file at once */
    void *ctx;
} deck_fs_t;

enum { DECK_READ_OK = 0, DECK_READ_ABSENT = -1, DECK_READ_ERROR = -2, DECK_READ_SIZE = -3, DECK_READ_NOMEM = -4,
       DECK_READ_CANCELLED = -5 };
/** The whole file at path into a new buffer from fs->alloc (*buf, *len; the caller frees it with fs->free): one open,
 *  reads of fs->chunk bytes. DECK_READ_SIZE if it is shorter than min or longer than max (nothing read), CANCELLED when
 *  cancelled(ctx) (asked between reads) says so. Nothing is allocated unless DECK_READ_OK is returned. */
int deck_fs_read_file(const deck_fs_t *fs, const char *path, size_t min, size_t max, uint8_t **buf, size_t *len,
                      bool (*cancelled)(void *ctx), void *cctx);

/** A loaded icon file: the whole file (header included) in data, from fs->alloc. */
typedef struct {
    deck_image_t im;
    uint8_t *data;
    size_t len;
} deck_icon_t;
/** Load /cache/icons/<hh>/<hex>; false (nothing allocated) if it is missing or fails the header rules. Blocking card
 *  reads: the deck worker task (never the LVGL task). */
bool deck_icon_load(const deck_fs_t *fs, const uint8_t sha[DECK_SHA_LEN], deck_icon_t *out);
void deck_icon_free(const deck_fs_t *fs, deck_icon_t *ic);

/* ------------------------------------------------------------------------------------------------ the clean-up */

/*
 * The icon clean-up (README "Icons", "Clean-up on the device"): keeps every file named by an icon of the deck.cbor of
 * every cached profile (/hosts/<id>/deck.cbor) and of every staged /hosts/<id>/.incoming/deck.cbor, removes every other
 * file under /cache/icons/ and the subdirectories left empty.
 *
 * A state machine in bounded steps, started (or started over) by deck_gc_request on the link task (on_store_changed,
 * dbg.deck_act): the deck worker task does the reading (deck_gc_work: one directory listing or one section per step;
 * every listing is one linear pass), the link task the removals (deck_gc_link_step, from the tick: a few files per
 * step within a time budget). A request while one runs drops the old one's state and starts over.
 *
 * Why the removals are the link task's: a sync in progress stages its section, then asks for (STATs) each icon and
 * uploads only the missing ones, one request at a time, all through the link task. A file is removed only in a link
 * step that either sees the same count of frames received (rx_count) as when the staged sections were last read, or
 * finds, in that step, no staged section of the session's computer (session_staged: only the session's computer can
 * BEGIN a sync in this session, so only its .incoming/deck.cbor can lead to a COMMIT; the handshake cleared every
 * other's). Otherwise frames since then may have staged a section and STATed one of the files about to go: the staged
 * sections are read again first (their icons join the kept set). No frame is dispatched while a link step runs, so the
 * check and the removals cannot be overtaken; steady traffic with no sync costs one check per step, not a rescan.
 *
 * Nothing is removed when the kept set cannot be built completely (a read error, no memory): the run stops
 * ("aborted") rather than delete a file a profile may name. The lock (env.lock) guards only the phase and the
 * counters, never card I/O.
 */
typedef struct {
    const deck_fs_t *fs;
    uint32_t (*rx_count)(void *ctx);  /* frames received from the host so far (the link's rx_frames); NULL: none */
    /** The link task: 0 if the session's computer has no staged section now (or there is no session), 1 if it has one
     *  or that cannot be told (an I/O error). NULL: always 1 (any frame means a rescan). */
    int (*session_staged)(void *ctx);
    uint32_t (*now_ms)(void);         /* NULL: no time budget (step_max only) */
    void (*lock)(void *ctx);
    void (*unlock)(void *ctx);
    void *ctx;
    uint16_t step_ms;                 /* a removal step stops starting removals after this long (at least one) */
    uint16_t step_max;                /* entries per removal step; 0 = DECK_GC_STEP_MAX */
} deck_gc_env_t;

#define DECK_GC_STEP_MAX 16
#define DECK_GC_STEP_MS 20

typedef enum { DECK_GC_IDLE = 0, DECK_GC_READING, DECK_GC_REMOVING } deck_gc_state_t;
const char *deck_gc_state_name(uint8_t st);

typedef struct {
    uint8_t state;                    /* deck_gc_state_t */
    uint32_t requests;                /* deck_gc_request calls */
    uint32_t runs;                    /* clean-ups that went to the end */
    uint32_t restarts;                /* requests that dropped a running clean-up */
    uint32_t rescans;                 /* staged sections read again because frames came in before a removal */
    uint32_t checks;                  /* frames came in, and the session's computer had nothing staged: no rescan */
    uint32_t aborted;                 /* stopped with nothing more removed (a read error, no memory) */
    uint32_t removed;                 /* files removed, since init */
    uint32_t pending;                 /* entries left to remove in the running clean-up */
    uint32_t sections;                /* sections read by the running (or the last) clean-up */
    uint32_t work_steps, link_steps;  /* steps that did something, since init */
    uint32_t max_link_step_ms;        /* the longest removal step */
    uint32_t last_ms;                 /* the last completed run, request to its end */
} deck_gc_stats_t;

typedef struct deck_gc deck_gc_t;
/** A clean-up state machine (allocated with env->fs->alloc); NULL without memory. */
deck_gc_t *deck_gc_new(const deck_gc_env_t *env);
void deck_gc_delete(deck_gc_t *g);
/** Start a clean-up, or start the running one over (link task). The worker has work afterwards. */
void deck_gc_request(deck_gc_t *g);
/** The worker task: one bounded reading step; true if it did one (call again), false if there is nothing to read now
 *  (idle, or the link task's removals are due). */
bool deck_gc_work(deck_gc_t *g);
/** The link task, every tick: one bounded removal step when one is due. Returns the files removed by it; *wake is set
 *  when the worker has work now (the staged sections are to be read again). */
uint32_t deck_gc_link_step(deck_gc_t *g, bool *wake);
void deck_gc_stats(deck_gc_t *g, deck_gc_stats_t *out);
/** A whole clean-up at once with no frames from a host: request, then worker and link steps until idle (host tests).
 *  Returns the number of files removed. */
uint32_t deck_gc_run(const deck_fs_t *fs);

/* ------------------------------------------------------------------------------------------------ the icon cache */

/*
 * The icon files the page draws (README "Icons"). The slots are the LVGL task's: it finds files, says which ones the
 * page needs and the cache lacks (deck_icons_want), and adopts loaded files into slots (deck_icons_adopt; least
 * recently used first out, within the byte budget; a slot a tile draws is never dropped -- the budget is exceeded
 * rather). The deck worker task loads the wanted files one at a time (deck_icons_work) without holding any lock the
 * LVGL task needs: the hand-off (wanted list, the file being loaded, finished loads) is under env.lock, which is held
 * only for copying. A file that is missing or fails the header rules is remembered as such (a slot with ok false)
 * until deck_icons_forget_missing (the next layout or page). Content-addressed: a slot's file never changes.
 */
#define DECK_ICON_SLOTS 48
#define DECK_ICON_BUDGET (2u * 1024 * 1024) /* bytes of icon files kept: one page never needs more than its bodies'
                                               area (448 x 448 x 3 for fill images) plus its glyphs, ~0.7 MB */
#define DECK_ICON_WANT (2 * DECK_TILES_MAX) /* a tile's icon and, when that file is unusable, the layout's */
#define DECK_ICON_DONE 8                    /* finished loads waiting to be adopted */
enum { DECK_ICONS_MISSING = -1, DECK_ICONS_UNKNOWN = -2 };

typedef struct {
    bool used, ok;
    uint8_t sha[DECK_SHA_LEN];
    uint32_t stamp;
    deck_icon_t ic;
} deck_icon_slot_t;

typedef struct {
    const deck_fs_t *fs;
    void (*lock)(void *ctx);
    void (*unlock)(void *ctx);
    void (*wake)(void *ctx);          /* the loader has work (called without the lock) */
    void (*drop)(void *ctx, int slot);/* slot's file is about to be freed (the screen's LVGL cache entry) */
    void *ctx;
    size_t budget;                    /* 0 = DECK_ICON_BUDGET */
} deck_icons_env_t;

typedef struct {
    deck_icons_env_t env;
    /* the LVGL task's */
    deck_icon_slot_t slot[DECK_ICON_SLOTS];
    uint32_t stamp;
    size_t bytes;                     /* of the loaded slots */
    /* the hand-off (env.lock) */
    uint8_t want[DECK_ICON_WANT][DECK_SHA_LEN];
    uint8_t n_want;
    bool busy;                        /* the loader is reading busy_sha */
    uint8_t busy_sha[DECK_SHA_LEN];
    struct { uint8_t sha[DECK_SHA_LEN]; bool ok; deck_icon_t ic; } done[DECK_ICON_DONE];
    uint8_t n_done;
    uint32_t loads, missing;          /* files read (found / missing or invalid), since init */
    uint32_t wants;                   /* deck_icons_want calls that changed the list */
    uint8_t ask[DECK_ICON_WANT][DECK_SHA_LEN]; /* the LVGL task's scratch for the list it passes to deck_icons_want
                                                  (here, in PSRAM with the rest, not on its stack or in internal RAM) */
} deck_icons_t;

void deck_icons_init(deck_icons_t *c, const deck_icons_env_t *env);
/** LVGL task: the slot of a loaded file (>= 0), DECK_ICONS_MISSING (known to be missing or invalid) or
 *  DECK_ICONS_UNKNOWN (not loaded yet). Marks a found slot as just used. */
int deck_icons_find(deck_icons_t *c, const uint8_t sha[DECK_SHA_LEN]);
/** LVGL task: the files the page needs that the cache lacks, in drawing order (at most DECK_ICON_WANT; n 0: none).
 *  Replaces the previous list; a file being loaded or loaded and not yet adopted is not asked for again. Wakes the
 *  loader when the list is not empty. */
void deck_icons_want(deck_icons_t *c, const uint8_t (*sha)[DECK_SHA_LEN], int n);
/** LVGL task: takes the finished loads into slots, dropping least recently used slots outside `shown` (a bit per slot
 *  drawn now) to keep the byte budget. Returns how many files were adopted; the first max of their hashes are written
 *  to got (NULL: none). */
int deck_icons_adopt(deck_icons_t *c, uint64_t shown, uint8_t (*got)[DECK_SHA_LEN], int max);
/** LVGL task: forget the files known to be missing (outside `shown`), so they are looked for again. */
void deck_icons_forget_missing(deck_icons_t *c, uint64_t shown);
/** Any file wanted, being loaded, or loaded and not yet adopted. Any task. */
bool deck_icons_pending(deck_icons_t *c);
/** The deck worker task: load the first wanted file; true if it loaded one (call again), false if there is nothing to
 *  do now (nothing wanted, or DECK_ICON_DONE loads wait to be adopted: deck_icons_adopt wakes the loader). */
bool deck_icons_work(deck_icons_t *c);

/** Every icon hash a deck.cbor names (any page, any button, any 32-byte "icon"): fn per hash, in section order.
 *  False if the section is not CBOR with a pages array. */
bool deck_section_icons(const uint8_t *data, size_t len, void (*fn)(void *ctx, const uint8_t sha[DECK_SHA_LEN]),
                        void *ctx);

#ifdef __cplusplus
}
#endif
