/*
 * The icon files the Quick Actions page draws (docs/contracts/deck/README.md "Icons"; deck_internal.h has the rules):
 * the LVGL task's cache of loaded files (slots, least recently used first out, within a byte budget) and the hand-off
 * with the deck worker task, which reads the files off the LVGL lock. Portable C (host-tested:
 * test_host/test_deck_icons.c).
 *
 * Before this, the page read each file on the LVGL task while drawing, with the LVGL lock held: a new layout or a
 * folder of 36 icons stalled touches and every other screen for the length of 36 card reads. Now the page draws a tile
 * without its icon until the file is here (its label and body as usual) and repaints that tile when it arrives.
 */
#include <string.h>
#include "deck_internal.h"

static void lock(deck_icons_t *c)
{
    if (c->env.lock) c->env.lock(c->env.ctx);
}
static void unlock(deck_icons_t *c)
{
    if (c->env.unlock) c->env.unlock(c->env.ctx);
}

void deck_icons_init(deck_icons_t *c, const deck_icons_env_t *env)
{
    memset(c, 0, sizeof *c);
    if (env) c->env = *env;
    if (!c->env.budget) c->env.budget = DECK_ICON_BUDGET;
}

/* ------------------------------------------------------------------------------------------------ the LVGL task */

static void slot_free(deck_icons_t *c, int i)
{
    deck_icon_slot_t *s = &c->slot[i];
    if (s->ok) {
        if (c->env.drop) c->env.drop(c->env.ctx, i); /* LVGL may key a cache by the descriptor */
        c->bytes -= s->ic.len;
        deck_icon_free(c->env.fs, &s->ic);
    }
    memset(s, 0, sizeof *s);
}

int deck_icons_find(deck_icons_t *c, const uint8_t sha[DECK_SHA_LEN])
{
    for (int i = 0; i < DECK_ICON_SLOTS; i++) {
        deck_icon_slot_t *s = &c->slot[i];
        if (s->used && memcmp(s->sha, sha, DECK_SHA_LEN) == 0) {
            s->stamp = ++c->stamp;
            return s->ok ? i : DECK_ICONS_MISSING;
        }
    }
    return DECK_ICONS_UNKNOWN;
}

static bool shown_bit(uint64_t shown, int i) { return (shown >> i) & 1u; }

/* The least recently used slot outside shown (loaded only, or any used one); -1 if none. */
static int lru(const deck_icons_t *c, uint64_t shown, bool loaded_only)
{
    int best = -1;
    for (int i = 0; i < DECK_ICON_SLOTS; i++) {
        const deck_icon_slot_t *s = &c->slot[i];
        if (!s->used || shown_bit(shown, i) || (loaded_only && !s->ok)) continue;
        if (best < 0 || s->stamp < c->slot[best].stamp) best = i;
    }
    return best;
}

/* Drop loaded files no tile draws until need more bytes fit the budget (least recently used first). */
static void make_room(deck_icons_t *c, size_t need, uint64_t shown)
{
    while (c->bytes + need > c->env.budget) {
        int i = lru(c, shown, true);
        if (i < 0) return; /* everything loaded is on screen: go over the budget rather than drop a drawn icon */
        slot_free(c, i);
    }
}

void deck_icons_want(deck_icons_t *c, const uint8_t (*sha)[DECK_SHA_LEN], int n)
{
    if (n < 0) n = 0;
    if (n > DECK_ICON_WANT) n = DECK_ICON_WANT;
    lock(c);
    int k = 0;
    bool changed = false;
    for (int i = 0; i < n; i++) { /* written in place (no copy on the LVGL task's stack) */
        bool skip = c->busy && memcmp(c->busy_sha, sha[i], DECK_SHA_LEN) == 0; /* on its way */
        for (int d = 0; d < c->n_done && !skip; d++) skip = memcmp(c->done[d].sha, sha[i], DECK_SHA_LEN) == 0;
        for (int j = 0; j < k && !skip; j++) skip = memcmp(c->want[j], sha[i], DECK_SHA_LEN) == 0;
        if (skip) continue;
        if (k >= c->n_want || memcmp(c->want[k], sha[i], DECK_SHA_LEN) != 0) changed = true;
        memcpy(c->want[k++], sha[i], DECK_SHA_LEN);
    }
    if (k != c->n_want) changed = true;
    c->n_want = (uint8_t)k;
    if (changed) c->wants++;
    unlock(c);
    if (k && c->env.wake) c->env.wake(c->env.ctx);
}

int deck_icons_adopt(deck_icons_t *c, uint64_t shown, uint8_t (*got)[DECK_SHA_LEN], int max)
{
    struct { uint8_t sha[DECK_SHA_LEN]; bool ok; deck_icon_t ic; } done[DECK_ICON_DONE];
    lock(c);
    const int n = c->n_done;
    memcpy(done, c->done, sizeof done[0] * (size_t)n);
    c->n_done = 0;
    const bool more = c->n_want > 0;
    unlock(c);
    int out = 0;
    for (int d = 0; d < n; d++) {
        int i = -1;
        for (int k = 0; k < DECK_ICON_SLOTS && i < 0; k++)
            if (c->slot[k].used && memcmp(c->slot[k].sha, done[d].sha, DECK_SHA_LEN) == 0) i = k;
        if (i >= 0) { /* (known already: keep what is there) */
            deck_icon_free(c->env.fs, &done[d].ic);
            continue;
        }
        if (done[d].ok) make_room(c, done[d].ic.len, shown);
        for (int k = 0; k < DECK_ICON_SLOTS && i < 0; k++)
            if (!c->slot[k].used) i = k;
        if (i < 0 && (i = lru(c, shown, false)) >= 0) slot_free(c, i);
        if (i < 0) { /* every slot is drawn (cannot happen: a page has at most 37 tiles) */
            deck_icon_free(c->env.fs, &done[d].ic);
            continue;
        }
        deck_icon_slot_t *s = &c->slot[i];
        s->used = true;
        s->ok = done[d].ok;
        memcpy(s->sha, done[d].sha, DECK_SHA_LEN);
        s->stamp = ++c->stamp;
        s->ic = done[d].ic;
        if (s->ok) c->bytes += s->ic.len;
        if (got && out < max) memcpy(got[out], s->sha, DECK_SHA_LEN);
        out++;
    }
    if (n && more && c->env.wake) c->env.wake(c->env.ctx); /* the loader may have stopped at a full hand-off */
    return out;
}

void deck_icons_forget_missing(deck_icons_t *c, uint64_t shown)
{
    for (int i = 0; i < DECK_ICON_SLOTS; i++)
        if (c->slot[i].used && !c->slot[i].ok && !shown_bit(shown, i)) slot_free(c, i);
}

bool deck_icons_pending(deck_icons_t *c)
{
    lock(c);
    bool p = c->n_want || c->busy || c->n_done;
    unlock(c);
    return p;
}

/* ------------------------------------------------------------------------------------------------ the loader */

bool deck_icons_work(deck_icons_t *c)
{
    lock(c);
    if (!c->n_want || c->n_done >= DECK_ICON_DONE || c->busy) {
        unlock(c);
        return false;
    }
    uint8_t sha[DECK_SHA_LEN];
    memcpy(sha, c->want[0], DECK_SHA_LEN);
    memmove(c->want[0], c->want[1], (size_t)(c->n_want - 1) * DECK_SHA_LEN);
    c->n_want--;
    c->busy = true;
    memcpy(c->busy_sha, sha, DECK_SHA_LEN);
    unlock(c);

    deck_icon_t ic;
    const bool ok = deck_icon_load(c->env.fs, sha, &ic); /* the card, with no lock of ours held */

    lock(c);
    c->busy = false;
    memcpy(c->done[c->n_done].sha, sha, DECK_SHA_LEN);
    c->done[c->n_done].ok = ok;
    c->done[c->n_done].ic = ic;
    c->n_done++;
    if (ok) c->loads++;
    else c->missing++;
    unlock(c);
    return true;
}
