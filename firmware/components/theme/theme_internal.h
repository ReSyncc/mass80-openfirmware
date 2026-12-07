/*
 * theme (firmware side of docs/contracts/theme): the portable parts, shared by the component's sources and its host
 * tests (test_host/). No ESP-IDF and no LVGL here.
 *
 *   theme_section.c   the theme.cbor decoder with every fallback of "Device behaviour when reading the section"
 *   theme_image.c     the image file header check ("Image files") and pixel reads
 *   theme_core.c      what theme-fw keeps and decides: the activation on every profile activation (PROFILE_SECTION),
 *                     the neutral-profile theme in NVS, keyboard picks and their report (SD_KEY "theme"), the picker
 *                     list and its pages, wallpaper selection / rotation / cache clean-up, the dbg.theme provenance
 *                     (ui_theme_dbg_provenance) and the dbg.theme_act request -- every side effect behind theme_ops_t
 *
 * Device glue (not host-compiled): theme_esp.c (the ops: LVGL lock, ui_theme_apply, NVS, the SD card, power state;
 * boot hooks, the tick, dbg.theme_act), theme_picker.c (the Theme row and its sub-page, LVGL).
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "m80_cbor.h"
#include "profile.h"
#include "settings_device.h"
#include "ui_theme.h"

#ifdef __cplusplus
extern "C" {
#endif

#define THEME_SECTION_MAX 8192        /* bytes of theme.cbor (contract "Profile section") */
#define THEME_ALT_MAX 8               /* alt entries considered */
#define THEME_NAME_MAX 48             /* bytes of an alt name */
#define THEME_WP_MAX 64               /* wp entries considered */
#define THEME_LIST_MAX (UI_BUILTIN_THEME_COUNT + THEME_ALT_MAX + 1) /* built-ins, alt, the active theme: 14 */
#define THEME_STORED_MAX 32           /* bytes of a stored neutral-profile id that are kept (longer: not a built-in) */
#define THEME_KEY "theme"             /* section name and report key */

/* ------------------------------------------------------------------------------------------------ the section */

typedef enum {
    THEME_WHY_NONE = 0,     /* the section is used */
    THEME_WHY_NO_SECTION,   /* neutral profile, or the host profile has no theme.cbor */
    THEME_WHY_UNREADABLE,   /* read error or larger than 8192 bytes */
    THEME_WHY_MALFORMED,    /* not CBOR, not a map, v absent / not a uint, c absent / not bytes */
    THEME_WHY_VERSION,      /* v is a uint other than 1 */
} theme_why_t;

typedef struct {
    ui_theme_t t;                       /* t.id: the entry's id (1-32 bytes) */
    char name[THEME_NAME_MAX + 1];
    uint8_t colors;                     /* words taken from the entry's c (the rest: the default theme's) */
} theme_alt_t;

typedef struct {
    theme_why_t why;                    /* NONE: the fields below hold the section; else top is the default theme */
    ui_theme_t top;                     /* the section's active theme; switches as they will be in effect */
    uint8_t colors;                     /* words taken from the top-level c */
    uint8_t n_alt;                      /* usable alt entries, in section order */
    theme_alt_t alt[THEME_ALT_MAX];
    uint8_t n_wp;                       /* wp entries considered (the first 64) */
    uint64_t wp_ok;                     /* bit i: entry i is a 32-byte string */
    uint8_t wp[THEME_WP_MAX][32];
    uint32_t wp_rotate_s;               /* as given (0 = no rotation; capped at UINT32_MAX) */
} theme_section_t;

/** Decode a whole theme.cbor of len bytes (data may be NULL for len 0). Never fails: out->why tells whether the
 *  section is used, and out always holds a complete theme (the default one when it is not). */
void theme_section_decode(const uint8_t *data, size_t len, theme_section_t *out);
/** The default theme (UI_BUILTIN_THEMES[UI_BUILTIN_THEME_DEFAULT], Graphite) as a ui_theme_t. */
void theme_default(ui_theme_t *out);
/** True if the two tables have the same colours and the same switches in effect (ids and schemes not compared). */
bool theme_same_look(const ui_theme_t *a, const ui_theme_t *b);

/* ------------------------------------------------------------------------------------------------ image files */

#define THEME_IMAGE_HEADER 12
#define THEME_WALLPAPER_SIZE 480

typedef struct {
    uint16_t w, h;
    uint8_t fmt;                        /* 0 RGB565, 1 RGB565 + A8, 2 A8 */
} theme_image_t;

/** Check an image file from its first hdr_len bytes and its total length: magic, w and h 1-480, fmt 0-2 and the
 *  exact length. False = treated as absent. */
bool theme_image_check(const uint8_t *hdr, size_t hdr_len, uint64_t file_len, theme_image_t *out);
/** A valid wallpaper: 480 x 480, fmt 0. */
bool theme_image_is_wallpaper(const theme_image_t *im);
/** Pixel (x, y) of a whole checked file: *rgb888 (0 for fmt 2) and *alpha (255 for fmt 0). False if out of range. */
bool theme_image_pixel(const uint8_t *file, size_t len, const theme_image_t *im, unsigned x, unsigned y,
                       uint32_t *rgb888, uint8_t *alpha);

/* ------------------------------------------------------------------------------------------------ the ops */

#define THEME_CACHE_NAME_MAX 72         /* a listed cache file name, NUL included (hash names are 64 characters) */
typedef char theme_cache_name_t[THEME_CACHE_NAME_MAX];

/*
 * Every side effect of the core. Any member may be NULL (a no-op; false / 0 / nothing). theme_esp.c installs the
 * device's at boot; the host tests install fakes.
 *
 * Locks: `lock` guards the core's state and is a leaf -- the core never calls another op while holding it.
 * `apply_lock` serialises applying (the LVGL lock on the device: recursive); the core takes it around every apply
 * and around reads of `current`, always before `lock`, never inside it.
 */
typedef struct {
    void (*lock)(void);
    void (*unlock)(void);
    void (*apply_lock)(void);
    void (*apply_unlock)(void);
    bool (*apply)(const ui_theme_t *t);              /* ui_theme_apply (apply_lock held) */
    const ui_theme_t *(*current)(void);              /* ui_theme_current (apply_lock held) */
    bool (*nvs_load)(char *buf, size_t n);           /* the stored neutral-profile id, NUL-terminated; false: none */
    bool (*nvs_store)(const char *id);
    bool (*sd_changed)(const char *key);             /* settings_device.h */
    bool (*sd_pending)(const char *key);
    bool (*display_lit)(void);                       /* power_core_state() is ON or DIM */
    bool (*wp_usable)(const uint8_t sha[32]);        /* /cache/wallpapers/<hex> is a valid 480 x 480 fmt 0 image */
    size_t (*each_section)(const char *name,         /* profile_each_section (link task) */
                           void (*fn)(void *ctx, const uint8_t host_id[16], const profile_section_data_t *d),
                           void *ctx);
    /** The files (not directories) of /cache/wallpapers/ in directory order, skipping the first `skip` of them;
     *  names that do not fit THEME_CACHE_NAME_MAX are not listed. Returns how many were written (<= max). */
    size_t (*cache_list)(size_t skip, theme_cache_name_t *names, size_t max);
    bool (*cache_remove)(const char *name);
} theme_ops_t;

/** The ops the core uses until theme_core_init() installs others (no locks, nothing applied or stored; the
 *  settings-device and profile seams called directly). */
extern const theme_ops_t THEME_OPS_DEFAULT;

/* ------------------------------------------------------------------------------------------------ the core */

typedef enum { THEME_SRC_DEFAULT = 0, THEME_SRC_SECTION, THEME_SRC_PICK } theme_src_t;

/** Install ops (NULL: THEME_OPS_DEFAULT) and reset every state to the power-on state. Boot, host tests. */
void theme_core_init(const theme_ops_t *ops);
/** Boot (before the first activation): read the neutral-profile theme id from NVS. */
void theme_core_load_stored(void);

/** The PROFILE_SECTION callbacks (docs/contracts/profiles/README.md "Seams"): every activation, every store change. */
void theme_core_on_activate(const profile_activation_t *a, const profile_section_data_t *d);
void theme_core_store_changed(void);
/** Link task, every M80_TICK: a deferred apply (after a report's answer) and the wallpaper rotation. */
void theme_core_tick(uint32_t now_ms);

/** The SD_KEY "theme" callbacks (settings_device.h): the picked id; the answer to its report. */
bool theme_core_encode(m80_cbor_writer_t *w);
void theme_core_outcome(sd_outcome_t o, const char *reason);

/** dbg.theme's provenance keys "source", "why", "colors", "alt", "stored", "wp" (ui_theme_dbg_provenance). */
bool theme_core_provenance(m80_cbor_writer_t *w);

/* the picker */
typedef enum { THEME_ENTRY_BUILTIN = 0, THEME_ENTRY_ALT, THEME_ENTRY_ACTIVE } theme_entry_kind_t;
typedef struct {
    uint8_t kind;                       /* theme_entry_kind_t */
    uint8_t colors;                     /* words from a section (alt entries); 0 for built-ins */
    char name[THEME_NAME_MAX + 1];      /* as shown, before upper-casing */
    ui_theme_t t;                       /* the card's own theme, switches as in effect */
} theme_entry_t;
typedef struct {
    uint8_t n;
    int8_t ring;                        /* the card with the active id, else the first that looks like the table in
                                           effect, else -1 (contract "Themes on the keyboard") */
    theme_entry_t e[THEME_LIST_MAX];
} theme_list_t;

/** The Theme page's themes: the built-ins, the usable alt entries of the current profile, then the active theme if
 *  its id is in neither. Zero-filled first, so two lists of the same content compare equal with memcmp. Reads the
 *  table in effect: apply_lock held (the LVGL task). */
void theme_core_list(theme_list_t *out);
/** The name shown for the active theme (the Theme row's value). apply_lock held. */
void theme_core_active_name(char *buf, size_t n);
/** A card was picked: apply it at once, report it or apply the no-computer rule (contract "Themes on the
 *  keyboard"). LVGL task. */
void theme_core_pick(const theme_entry_t *e);

/* pages (design/components/keyboard/theme-card.md "Which slots show what") */
#define THEME_SLOTS 6
enum { THEME_SLOT_EMPTY = -1, THEME_SLOT_HINT = -2, THEME_SLOT_MORE = -3 };
/** How many pages n themes take: 1 up to 6, else ceil(n / 5). */
int theme_pages(int n);
/** The page (0-based) holding entry `index` of n; 0 for an index out of range. */
int theme_page_of(int n, int index);
/** What each of the six slots of `page` shows: an entry index, THEME_SLOT_HINT, _MORE or _EMPTY. */
void theme_page_slots(int n, int page, int8_t slot[THEME_SLOTS]);

/* dbg.theme_act */
/** Parse {"source": "neutral" | "cache" | "sync", "path": text | null}. Returns 0, or M80_ERR_BAD_PAYLOAD with
 *  *bad naming the key. path gets "" and *has_path false for null or no path. */
int theme_act_parse(m80_cbor_item_t value, profile_source_t *src, char *path, size_t path_n, bool *has_path,
                    const char **bad);

/* diagnostics and tests */
typedef struct {
    theme_src_t src;
    theme_why_t why;
    uint8_t colors;
    uint8_t alt;                        /* usable alt entries of the current profile */
    bool neutral;                       /* the current profile is the neutral one */
    bool stored_present;
    char stored[THEME_STORED_MAX + 1];
    int wp;                             /* selected wallpaper index, or -1 */
    bool pick;                          /* a keyboard pick is on screen */
    bool pick_reported;                 /* ... reported, its answer not yet in */
    bool held;                          /* an activation is held back */
    char held_id[UI_THEME_ID_MAX + 1];  /* its top-level id */
    bool dirty;                         /* a change waits for the tick to be applied */
    ui_theme_t want;                    /* what theme-fw shows (or will at the next tick) */
} theme_snapshot_t;
void theme_core_snapshot(theme_snapshot_t *s);

#ifdef __cplusplus
}
#endif
