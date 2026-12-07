/*
 * imaging (docs/contracts/imaging/README.md "On the device: the Home background", seam S3): the portable parts, shared
 * by the component's sources and its host tests (test_host/). No ESP-IDF and no LVGL here, so imaging.h (which
 * includes lvgl.h) is not included: the two seam functions that are portable are declared again below with the same
 * prototypes, and the modes and statuses have portable twins (imaging_esp.c checks they agree).
 *
 *   imaging_file.c   the image file rules (docs/contracts/theme/README.md "Image files") and the POSIX reads:
 *                    imaging_file_check, imaging_file_read (behind imaging_file_load) and the background loader's read
 *   imaging_core.c   the Home background: requests, the loader's jobs, the two buffers, commits, the wallpaper
 *                    selection polling, dbg.imaging (GET and the SET's parsing) -- every side effect behind
 *                    imaging_ops_t
 *
 * Device glue (not host-compiled): imaging_esp.c (the ops: PSRAM buffers, the loader task, the LVGL image object and
 * its timer; imaging.h; dbg.imaging's registration).
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "m80_cbor.h"

#ifdef __cplusplus
extern "C" {
#endif

/* ------------------------------------------------------------------------------------------------ image files */

#define IMAGING_HEADER 12                                          /* "M80I" w:u16 h:u16 fmt:u8 rsv:u8 rsv:u16 */
#define IMAGING_SIDE_MAX 480
#define IMAGING_BG_SIDE 480                                        /* a background: 480 x 480, fmt 0 */
#define IMAGING_BG_PIXELS ((size_t)IMAGING_BG_SIDE * IMAGING_BG_SIDE * 2) /* 460,800 */
#define IMAGING_BG_FILE (IMAGING_HEADER + IMAGING_BG_PIXELS)      /* 460,812 */

typedef struct {
    uint16_t w, h;
    uint8_t fmt;                        /* 0 RGB565, 1 RGB565 + A8, 2 A8 */
} imaging_hdr_t;

/** The header rules: the first n bytes of a file of file_len bytes start with "M80I", w and h are 1-480, fmt is 0-2
 *  and file_len is exactly 12 + the pixel bytes. False = treated as absent. */
bool imaging_hdr_parse(const uint8_t *hdr, size_t n, uint64_t file_len, imaging_hdr_t *out);
/** Bytes after the header: w·h·2 (fmt 0), w·h·3 (fmt 1), w·h (fmt 2). */
size_t imaging_hdr_pixel_bytes(const imaging_hdr_t *h);

/** imaging.h: the file at path is a valid image of exactly w x h in fmt (header and length only). Any task. */
bool imaging_file_check(const char *path, uint16_t w, uint16_t h, uint8_t fmt);

/** Read the image file at path (behind imaging_file_load): its header (w <= max_w, h <= max_h) into *hdr and its pixel
 *  bytes into *buf -- the buffer given (*buf, *cap bytes) when it is large enough, else a new one from alloc_fn, which
 *  replaces it (the old one is released with free_fn). False: missing, invalid, larger than the limits, no memory or a
 *  read error; then *hdr, *buf and *cap are unchanged (a read error after the header may leave a reused buffer partly
 *  overwritten). Blocking reads. */
bool imaging_file_read(const char *path, uint16_t max_w, uint16_t max_h, imaging_hdr_t *hdr, uint8_t **buf,
                       size_t *cap, void *(*alloc_fn)(size_t n), void (*free_fn)(void *p));

enum { IMAGING_LOAD_OK = 0, IMAGING_LOAD_FAILED, IMAGING_LOAD_CANCELLED };

/** The background loader's read: the whole file at path, which must be a 480 x 480 fmt 0 image file of exactly
 *  IMAGING_BG_FILE bytes, header included, into dst (IMAGING_BG_FILE bytes; the pixels start at dst + 12). Read from
 *  offset 0 in chunks of `chunk` bytes (a multiple of 512), so with dst cache-line aligned every whole sector lands on
 *  an aligned address and the card's DMA writes it in place. cancelled(ctx), when given, is asked after every chunk:
 *  true stops the read (IMAGING_LOAD_CANCELLED). Returns IMAGING_LOAD_*; dst holds garbage unless OK. */
int imaging_bg_read(const char *path, uint8_t *dst, size_t chunk, bool (*cancelled)(void *ctx), void *ctx);

/* ------------------------------------------------------------------------------------------------ the core */

/* Twins of imaging.h's imaging_bg_mode_t and imaging_status_t (same values). */
enum { IMAGING_MODE_NONE = 0, IMAGING_MODE_WALLPAPER, IMAGING_MODE_ARTWORK };
enum { IMAGING_ST_IDLE = 0, IMAGING_ST_PENDING, IMAGING_ST_READY, IMAGING_ST_FAILED };

enum { IMAGING_DIR_WALLPAPERS = 0, IMAGING_DIR_MEDIA };            /* /cache/wallpapers/<hex>, /cache/media/<hex> */

typedef struct {
    bool has;                           /* false: nothing to draw */
    uint8_t dir;                        /* IMAGING_DIR_* */
    uint8_t sha[32];
} imaging_file_t;

/** "/cache/wallpapers/<64 hex>" or "/cache/media/<64 hex>" after `root` (the SD mount point on the device). */
void imaging_file_path(const imaging_file_t *f, const char *root, char *out, size_t n);
/** 64 lowercase hex digits and a NUL. */
void imaging_hex(const uint8_t sha[32], char out[65]);

/*
 * Every side effect of the core. Any member may be NULL (a no-op; false / 0 / nothing). imaging_esp.c installs the
 * device's at boot; the host tests install fakes.
 *
 * `lock` guards the core's state. The core calls only `alloc` and `wake` with it held (both leaves: they never call
 * back into imaging); `wp_selected`, `wp_gen`, `load`, `loaded` and `draw` are called without it.
 */
typedef struct {
    void (*lock)(void);
    void (*unlock)(void);
    bool (*wp_selected)(uint8_t sha[32]);  /* theme_wallpaper.h (any task) */
    uint32_t (*wp_gen)(void);
    uint32_t (*now_ms)(void);
    bool (*alloc)(void);                   /* the two background buffers, once, on the first load: false = no memory */
    void (*wake)(void);                    /* a job is pending: wake the loader task */
    /** The loader task: read file f into background buffer buf (0 or 1); IMAGING_LOAD_*. cancelled(ctx) tells whether
     *  the job has been replaced by a newer request (then stop: IMAGING_LOAD_CANCELLED). */
    int (*load)(const imaging_file_t *f, int buf, bool (*cancelled)(void *ctx), void *ctx);
    void (*loaded)(void);                  /* the loader task: a request that commits by itself is no longer pending */
    void (*draw)(int buf);                 /* LVGL task: show buffer buf (-1: hide the image); invalidate the page */
    void (*start)(void);                   /* M80_PHASE_LINK: start the loader task */
} imaging_ops_t;

/** The ops the core uses until imaging_core_init() installs others (all NULL). */
extern const imaging_ops_t IMAGING_OPS_DEFAULT;

/** Install ops (NULL: IMAGING_OPS_DEFAULT) and reset every state to the power-on state. Boot, host tests. */
void imaging_core_init(const imaging_ops_t *ops);

/** imaging_bg_request (LVGL task); auto_commit: commit by itself once it is no longer pending (dbg.imaging). */
void imaging_core_request(int mode, const uint8_t sha[32], bool auto_commit);
/** imaging_bg_status, imaging_bg_commit, imaging_bg_on_image (LVGL task). */
int imaging_core_status(void);
bool imaging_core_commit(void);
bool imaging_core_on_image(void);
/** The buffer drawn now, or -1 (no image): what a background object created late must show. */
int imaging_core_drawn_buf(void);
/** Every 250 ms (LVGL timer): follow theme-fw's selection in WALLPAPER mode, and commit what commits by itself (a
 *  rotation step of a drawn wallpaper, a dbg.imaging request) once it is no longer pending. */
void imaging_core_poll(void);
/** The loader task: run the pending job, if any. True if one ran (call again until false, then wait for `wake`). */
bool imaging_core_work(void);

/* diagnostics and tests */
typedef struct {
    bool requested;                     /* any request since boot (status IDLE otherwise) */
    int mode;                           /* IMAGING_MODE_* of the last request */
    int status;                         /* IMAGING_ST_* */
    imaging_file_t file;                /* the requested file (has false: nothing to draw) */
    imaging_file_t shown;               /* the file drawn now */
    bool auto_commit;
    bool allocated, alloc_failed;
    int front;                          /* the buffer that holds what is drawn (or was last) */
    bool job_pending, loading;
    uint32_t loads, failures, commits;
    bool has_load_ms;
    uint32_t load_ms;
} imaging_snapshot_t;
void imaging_core_snapshot(imaging_snapshot_t *s);

/** GET dbg.imaging (README "Diagnostics and test hook"): {"mode", "sha", "status", "shown", "on_image", "loads",
 *  "failures", "commits", "alloc_failed", "load_ms"}. Any task. */
void imaging_core_dbg(m80_cbor_writer_t *w);
/** Parse SET dbg.imaging's value {"mode": "none" | "wallpaper" | "artwork", "sha"?: 64 hex digits}: 0, or
 *  M80_ERR_BAD_PAYLOAD with *bad naming the key ("value" when it is not a map; "sha" also when artwork has none). */
int imaging_dbg_parse(m80_cbor_item_t value, int *mode, uint8_t sha[32], bool *has_sha, const char **bad);

#ifdef __cplusplus
}
#endif
