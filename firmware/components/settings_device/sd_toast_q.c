/*
 * The toast's one slot: sd_toast_q.h. Portable C; the caller holds the toast's lock.
 */
#include <stdio.h>
#include <string.h>
#include "sd_toast_q.h"

static void copy(char *out, size_t n, const char *s)
{
    if (!out || !n) return;
    snprintf(out, n, "%s", s ? s : "");
}

void sd_tq_ask(sd_tq_t *q, uint8_t kind, const char *text, int64_t until_us)
{
    copy(q->text, sizeof q->text, text);
    q->kind = kind;
    q->seq++;
    q->until_us = until_us;
}

sd_tq_do_t sd_tq_tick(sd_tq_t *q, int64_t now_us, uint8_t *kind, char *text, size_t n, uint32_t *seq)
{
    if (q->seq != q->taken) {
        q->taken = q->seq;
        if (q->until_us > now_us) {
            if (kind) *kind = q->kind;
            copy(text, n, q->text);
            if (seq) *seq = q->seq;
            q->up = true;
            return SD_TQ_SHOW;
        }
    }
    if (q->up && q->until_us <= now_us) {       /* its time is over (or a newer one's was before it was taken) */
        q->up = false;
        return SD_TQ_HIDE;
    }
    return SD_TQ_KEEP;
}

bool sd_tq_end(sd_tq_t *q)
{
    if (!q->up) return false;
    q->up = false;
    if (q->taken == q->seq) q->until_us = 0;    /* the one up is the newest: ended (else the newer one stays due) */
    return true;
}

void sd_tq_drawn(sd_tq_t *q, uint32_t seq, const char *drawn)
{
    copy(q->drawn, sizeof q->drawn, drawn);
    q->drawn_seq = seq;
}

bool sd_tq_text(const sd_tq_t *q, int64_t now_us, bool drawn, char *out, size_t n)
{
    const bool due = q->until_us > now_us && (!drawn || q->drawn_seq == q->seq);
    if (due) copy(out, n, drawn ? q->drawn : q->text);
    return due;
}
