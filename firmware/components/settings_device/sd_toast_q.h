/*
 * The toast's one slot (design/components/keyboard/toast.md "One toast at a time"; docs/contracts/settings-device/
 * README.md "Seams": sd_toast, sd_toast_dismiss), portable C, host-tested (test_host/test_sd_toast_q.c). sd_toast()
 * asks from any task; the toast's LVGL timer (sd_widgets.c) takes at every tick what to draw; a tap on the toast and
 * sd_toast_dismiss() end the toast that is up. The caller holds the toast's lock around every call: nothing here draws
 * or calls out (sd_widgets.c runs the show hook and draws after taking the lock's answer).
 */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define SD_TQ_TEXT 96       /* the text kept: 95 bytes and the NUL */
#define SD_TQ_DRAWN 100     /* the text as the room rule drew it ("..." may add bytes) */

typedef struct {
    char text[SD_TQ_TEXT];      /* the newest request's text ... */
    uint8_t kind;               /* ... its sd_toast_kind_t ... */
    uint32_t seq;               /* ... and its number (every request counts) */
    int64_t until_us;           /* the newest request is due until then (0: ended) */
    uint32_t taken;             /* the request the timer took last */
    bool up;                    /* the timer's toast is on screen */
    char drawn[SD_TQ_DRAWN];    /* the text as drawn ... */
    uint32_t drawn_seq;         /* ... for this request */
} sd_tq_t;

typedef enum { SD_TQ_KEEP, SD_TQ_SHOW, SD_TQ_HIDE } sd_tq_do_t;

/** A new request (sd_toast): it replaces any other and is due until `until_us`. */
void sd_tq_ask(sd_tq_t *q, uint8_t kind, const char *text, int64_t until_us);

/** The timer's tick at `now_us`: SHOW a request newer than the one taken last that is still due (its kind, text and
 *  number into the out parameters; it is up from then on -- with a toast already up it replaces it in place), HIDE the
 *  toast that is up once its time is over, else KEEP. A request whose time is over before a tick takes it never
 *  shows. */
sd_tq_do_t sd_tq_tick(sd_tq_t *q, int64_t now_us, uint8_t *kind, char *text, size_t n, uint32_t *seq);

/** End the toast that is up (a tap on it, sd_toast_dismiss): true if one was up (hide it now); false, and nothing
 *  changes, without one. A request newer than the one up is not ended: the next tick shows it (sd_toast_dismiss
 *  hides what is drawn; a toast asked for at the same moment is not lost). */
bool sd_tq_end(sd_tq_t *q);

/** The text the room rule drew for request `seq`. */
void sd_tq_drawn(sd_tq_t *q, uint32_t seq, const char *drawn);

/** The toast now (dbg.settings): the newest request's text while it is due, false if none; `drawn`: only once that
 *  request is drawn, and its text as drawn. */
bool sd_tq_text(const sd_tq_t *q, int64_t now_us, bool drawn, char *out, size_t n);

#ifdef __cplusplus
}
#endif
