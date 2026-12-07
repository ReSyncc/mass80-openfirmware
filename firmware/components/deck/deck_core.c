/*
 * What the Deck keeps and decides (docs/contracts/deck/README.md "The Deck screen (firmware)"): the active layout and
 * its live state, the stack of open pages, the view, presses and the acknowledgements they wait for, the tile looks,
 * the toasts and PAGE to the host, and dbg.deck. Every side effect goes through deck_ops_t; time is passed in (uptime
 * ms), so the host tests drive it with a fake clock (test_host/test_deck_core.c).
 *
 * Tasks: activations, channel 5 EVTs, the link state and dbg.deck on the link task; touches and the tick on the LVGL
 * task; the screen reads frames (deck_core_frame) on the LVGL task. Every entry point takes the ops' lock (a leaf:
 * the ops called with it held never call back).
 */
#include <stdlib.h>
#include <string.h>
#include "deck_internal.h"
#include "deck_strings.h"

typedef struct {
    uint8_t set;                      /* DECK_LIVE_* */
    bool on;
    uint8_t hue, progress;
    uint8_t icon[DECK_SHA_LEN];
    char label[DECK_LABEL_MAX + 1];
    char badge[DECK_BADGE_MAX + 1];
} live_t;

enum { PH_NONE = 0, PH_DOWN, PH_LONG };

typedef struct {
    uint8_t phase;                    /* PH_* */
    bool back;                        /* on the Back tile */
    bool inputs;                      /* a push or toggle tile pressed while attached: INPUT is sent */
    bool unavailable;                 /* a push or toggle tile touched while Unavailable */
    bool lost;                        /* an INPUT of this press could not be queued: the rest is not sent either */
    int16_t button;                   /* layout index (-1: Back) */
    uint32_t id;                      /* press id (inputs only) */
    uint32_t t0;
    deck_rect_t rect;                 /* the tile's body */
    char page[DECK_ID_MAX + 1];       /* INPUT "page": the page shown at the touch */
    char bid[DECK_ID_MAX + 1];        /* INPUT "button" */
} press_t;

typedef struct {
    uint32_t press;
    int16_t button;
    bool running;                     /* an ACK running came: no time limit any more */
    uint32_t run_t;                   /* the run event's uptime */
} wait_t;

typedef struct {
    deck_ops_t ops;
    deck_layout_t lay;                /* the active layout (why != NONE: none) */
    deck_layout_t tmp;                /* decode target */
    live_t live[DECK_MAX_BUTTONS];
    uint8_t flash[DECK_MAX_BUTTONS];  /* 0, DECK_LOOK_ACK_OK or DECK_LOOK_ACK_FAILED */
    uint32_t flash_until[DECK_MAX_BUTTONS];
    uint16_t n_flash;
    uint8_t icon_state[DECK_MAX_BUTTONS]; /* deck_icon_state_t + 1; 0 = not drawn yet */
    bool attached;
    uint8_t stack_n;
    int8_t stack[DECK_STACK_MAX];     /* page indices, stack[0] = the root; the last is the page shown */
    press_t press;
    uint32_t press_counter;
    uint8_t n_wait;
    wait_t wait[DECK_WAIT_MAX];       /* oldest first */
    uint32_t inputs, acks, icons_removed;
    uint32_t inputs_lost, presses_lost; /* INPUTs the ops could not queue, and their presses */
    bool page_due;                    /* PAGE owed to the host (sent once attached, offered again until queued) */
    uint32_t rev, layout_gen;
} core_t;

static core_t *C;

static void lock(void)
{
    if (C->ops.lock) C->ops.lock(C->ops.ctx);
}
static void unlock(void)
{
    if (C->ops.unlock) C->ops.unlock(C->ops.ctx);
}

static void reset_state(void)
{
    deck_ops_t ops = C->ops;
    memset(C, 0, sizeof *C);
    C->ops = ops;
    C->lay.why = DECK_WHY_NEUTRAL;
}

void deck_core_init(const deck_ops_t *ops)
{
    deck_ops_t o = {0};
    if (ops) o = *ops;
    if (C) {
        if (C->ops.free) C->ops.free(C);
        else free(C);
        C = NULL;
    }
    C = o.alloc ? o.alloc(sizeof *C) : malloc(sizeof *C);
    if (!C) return;
    C->ops = o;
    reset_state();
}

void deck_core_reset(void)
{
    if (C) reset_state();
}

/* ------------------------------------------------------------------------------------------------ helpers */

static bool has_layout(void) { return C->lay.why == DECK_WHY_NONE && C->lay.n_pages > 0; }
static int shown(void) { return has_layout() && C->stack_n ? C->stack[C->stack_n - 1] : -1; }
static const deck_page_t *shown_page(void)
{
    int p = shown();
    return p >= 0 ? &C->lay.pages[p] : NULL;
}

static int page_by_id(const deck_layout_t *L, const char *id)
{
    for (int i = 0; i < L->n_pages; i++)
        if (strcmp(L->pages[i].id, id) == 0) return i;
    return -1;
}

static int button_by_id(const char *id)
{
    for (int i = 0; i < C->lay.n_buttons; i++)
        if (strcmp(C->lay.buttons[i].id, id) == 0) return i;
    return -1;
}

static const char *label_shown(int b)
{
    if (b < 0) return DECK_STR_BACK;
    return (C->live[b].set & DECK_LIVE_LABEL) ? C->live[b].label : C->lay.buttons[b].label;
}

static void changed(void) { C->rev++; }

static void send_page_if_due(void)
{
    int p = shown();
    if (!C->page_due || !C->attached || p < 0) return;
    /* not queued (the sender's queue is full): still owed, offered again at the next link tick */
    C->page_due = C->ops.send_page && !C->ops.send_page(C->ops.ctx, C->lay.pages[p].id);
}

static void page_changed(void)
{
    C->layout_gen++;
    C->page_due = true;
    changed();
    send_page_if_due();
}

static void toast(deck_toast_kind_t kind, deck_text_t t, const char *label, const char *reason)
{
    char text[DECK_TOAST_MAX];
    deck_toast_text(text, t, label, reason);
    if (C->ops.toast) C->ops.toast(C->ops.ctx, kind, text);
}

/* INPUT of the press under way. One the ops cannot queue ends what the host hears of this press: it gets a prefix of
 * the press's events, never an up or long without the down before it. The press itself goes on (its looks; its run
 * event waits for an ACK, and with none the "no reply" feedback follows at 5 s, as for a frame lost on the wire). */
static void send_input(deck_ev_t ev, uint32_t now)
{
    if (C->press.lost) {
        C->inputs_lost++;
        return;
    }
    if (!C->ops.send_input || C->ops.send_input(C->ops.ctx, C->press.page, C->press.bid, ev, now, C->press.id)) {
        C->inputs++;
        return;
    }
    C->press.lost = true;
    C->inputs_lost++;
    C->presses_lost++;
}

/* The press ends without a run (moved off, the pager scrolled, a page change, an activation): INPUT cancel. */
static void press_cancel(uint32_t now, bool send)
{
    if (C->press.phase == PH_NONE) return;
    if (send && C->press.inputs) send_input(DECK_EV_CANCEL, now);
    memset(&C->press, 0, sizeof C->press);
    changed();
}

static void flash(int b, uint8_t look, uint32_t now)
{
    if (b < 0 || b >= C->lay.n_buttons) return;
    if (!C->flash[b]) C->n_flash++;
    C->flash[b] = look;
    C->flash_until[b] = now + DECK_FLASH_MS;
    changed();
}

static void wait_remove(int k)
{
    memmove(&C->wait[k], &C->wait[k + 1], sizeof C->wait[0] * (size_t)(C->n_wait - k - 1));
    C->n_wait--;
}

static void wait_add(int b, uint32_t press, uint32_t now)
{
    if (C->n_wait == DECK_WAIT_MAX) wait_remove(0); /* a ninth: the oldest is forgotten silently */
    C->wait[C->n_wait++] = (wait_t){.press = press, .button = (int16_t)b, .running = false, .run_t = now};
}

static void waits_expire(uint32_t now)
{
    for (int k = 0; k < C->n_wait;) {
        wait_t *w = &C->wait[k];
        if (!w->running && (int32_t)(now - w->run_t) >= DECK_NO_REPLY_MS) {
            flash(w->button, DECK_LOOK_ACK_FAILED, now);
            toast(DECK_TOAST_FAILED, DECK_TEXT_FAILED, label_shown(w->button), DECK_STR_NO_REPLY);
            wait_remove(k);
        } else {
            k++;
        }
    }
}

static void forget_volatile(void)
{
    C->n_wait = 0;
    memset(C->flash, 0, sizeof C->flash);
    C->n_flash = 0;
}

/* The long press, once held 500 ms inside the tile: the run event. */
static void press_tick(uint32_t now)
{
    press_t *p = &C->press;
    if (p->phase == PH_DOWN && p->inputs && (int32_t)(now - p->t0) >= DECK_LONG_MS) {
        p->phase = PH_LONG;
        send_input(DECK_EV_LONG, now);
        wait_add(p->button, p->id, now);
        changed();
    }
}

/* Everything that follows from time alone, up to now: the long press, flash ends, "no reply". Every entry point with
 * a time runs it first, so the state at an event is the same whether or not a tick came in between. */
static void advance(uint32_t now)
{
    press_tick(now);
    if (C->n_flash) {
        for (int i = 0; i < C->lay.n_buttons; i++)
            if (C->flash[i] && (int32_t)(now - C->flash_until[i]) >= 0) {
                C->flash[i] = 0;
                C->n_flash--;
                changed();
            }
    }
    waits_expire(now);
}

/* ------------------------------------------------------------------------------------------------ activation */

void deck_core_on_activate(const profile_activation_t *a, const profile_section_data_t *d, uint32_t now)
{
    (void)a;
    if (!C) return;
    deck_section_from(d, &C->tmp); /* (link task, or the main task at boot: never two at once) */
    lock();
    advance(now);
    const bool had = has_layout();
    const bool same = memcmp(&C->tmp, &C->lay, sizeof C->lay) == 0;
    press_cancel(now, C->attached);
    forget_volatile();
    for (int i = 0; i < C->lay.n_buttons; i++)
        if (C->live[i].set) {
            memset(&C->live[i], 0, sizeof C->live[i]);
            changed();
        }
    if (!same) {
        /* the page shown stays if its id still exists, with the stack entries that still exist; else the first */
        char ids[DECK_STACK_MAX][DECK_ID_MAX + 1];
        int n = 0;
        for (int i = 0; i < C->stack_n && had; i++) memcpy(ids[n++], C->lay.pages[C->stack[i]].id, DECK_ID_MAX + 1);
        memcpy(&C->lay, &C->tmp, sizeof C->lay);
        memset(C->live, 0, sizeof C->live);
        memset(C->icon_state, 0, sizeof C->icon_state);
        C->stack_n = 0;
        if (has_layout()) {
            C->stack[C->stack_n++] = 0;
            int top = n ? page_by_id(&C->lay, ids[n - 1]) : -1;
            if (top > 0) /* (top 0: the page shown is the new root; -1: it is gone -- the root alone either way) */
                for (int i = 1; i < n; i++) { /* the entries above the old root that still exist as folder pages */
                    int p = page_by_id(&C->lay, ids[i]);
                    if (p > 0) C->stack[C->stack_n++] = (int8_t)p;
                }
        }
        if (had || has_layout()) C->layout_gen++;
    }
    changed();
    if (has_layout()) C->page_due = true; /* once after every activation with a layout (sent by the link tick) */
    unlock();
}

/* ------------------------------------------------------------------------------------------------ link */

void deck_core_set_attached(bool attached, uint32_t now)
{
    if (!C) return;
    lock();
    advance(now);
    if (attached != C->attached) {
        C->attached = attached;
        if (!attached) {
            press_cancel(now, false); /* the link counts as lost: nothing to tell it */
            C->n_wait = 0;            /* waiting presses are forgotten */
        }
        changed();
    }
    send_page_if_due();
    unlock();
}

void deck_core_tick(uint32_t now)
{
    if (!C) return;
    lock();
    advance(now);
    unlock();
}

/* ------------------------------------------------------------------------------------------------ channel 5 */

void deck_core_state_set(const deck_state_msg_t *m)
{
    if (!C) return;
    lock();
    int b = has_layout() ? button_by_id(m->button) : -1; /* ids the layout lacks are ignored */
    if (b >= 0) {
        live_t *L = &C->live[b];
        uint8_t set = m->keys & ~m->nulls, reset = m->nulls;
        if (m->keys & DECK_LIVE_BADGE && !(m->nulls & DECK_LIVE_BADGE) && !m->badge[0]) { /* "" hides it like null */
            set &= (uint8_t)~DECK_LIVE_BADGE;
            reset |= DECK_LIVE_BADGE;
        }
        L->set &= (uint8_t)~reset;
        if (set & DECK_LIVE_ON) L->on = m->on;
        if (set & DECK_LIVE_LABEL) memcpy(L->label, m->label, sizeof L->label);
        if (set & DECK_LIVE_ICON) memcpy(L->icon, m->icon, sizeof L->icon);
        if (set & DECK_LIVE_HUE) L->hue = m->hue;
        if (set & DECK_LIVE_BADGE) memcpy(L->badge, m->badge, sizeof L->badge);
        if (set & DECK_LIVE_PROGRESS) L->progress = m->progress;
        L->set |= set;
        if (m->keys) changed();
    }
    unlock();
}

void deck_core_ack(const deck_ack_msg_t *m, uint32_t now)
{
    if (!C) return;
    lock();
    C->acks++;
    advance(now); /* a wait already past its 5 s fails first: its late ACK is ignored */
    int k = 0;
    while (k < C->n_wait && C->wait[k].press != m->press) k++;
    if (k < C->n_wait) {
        wait_t *w = &C->wait[k];
        if (m->ok && m->running) {
            flash(w->button, DECK_LOOK_ACK_OK, now);
            w->running = true; /* keeps waiting, with no time limit */
        } else if (m->ok) {
            flash(w->button, DECK_LOOK_ACK_OK, now);
            if (w->running) toast(DECK_TOAST_FINISHED, DECK_TEXT_FINISHED, label_shown(w->button), NULL);
            wait_remove(k);
        } else {
            flash(w->button, DECK_LOOK_ACK_FAILED, now);
            toast(DECK_TOAST_FAILED, DECK_TEXT_FAILED, label_shown(w->button), m->has_reason ? m->reason : NULL);
            wait_remove(k);
        }
    }
    unlock();
}

static void open_page(int p, uint32_t now)
{
    if (p < 0 || p == shown()) return;
    press_cancel(now, C->attached);
    if (p == 0) {
        C->stack_n = 1; /* the first page closes every folder */
    } else {
        if (C->stack_n == DECK_STACK_MAX) { /* a 17th: the oldest above the root is forgotten */
            memmove(&C->stack[1], &C->stack[2], (size_t)(DECK_STACK_MAX - 2));
            C->stack_n--;
        }
        C->stack[C->stack_n++] = (int8_t)p;
    }
    page_changed();
}

void deck_core_host_page(const char *page, uint32_t now)
{
    if (!C) return;
    lock();
    advance(now);
    if (has_layout()) open_page(page_by_id(&C->lay, page), now);
    unlock();
}

/* ------------------------------------------------------------------------------------------------ touch */

static bool inside(const deck_rect_t *r, int x, int y)
{
    return x >= r->x && x < r->x + r->w && y >= r->y && y < r->y + r->h;
}

void deck_core_touch_down(int x, int y, uint32_t now)
{
    if (!C) return;
    lock();
    advance(now);
    const deck_page_t *P = shown_page();
    if (C->press.phase == PH_NONE && P) {
        press_t *p = &C->press;
        deck_box_t box;
        int hit = -2; /* -1: Back */
        if (shown() > 0) {
            deck_tile_box(P->cols, P->rows, 0, 0, 1, 1, &box);
            if (inside(&box.body, x, y)) hit = -1;
        }
        for (int i = 0; hit == -2 && i < P->n; i++) {
            const deck_button_t *b = &C->lay.buttons[P->first + i];
            deck_tile_box(P->cols, P->rows, b->x, b->y, b->w, b->h, &box);
            if (inside(&box.body, x, y)) hit = P->first + i;
        }
        if (hit != -2) {
            memset(p, 0, sizeof *p);
            p->phase = PH_DOWN;
            p->button = (int16_t)hit;
            p->t0 = now;
            p->rect = box.body;
            if (hit == -1) {
                p->back = true;
                changed();
            } else if (C->lay.buttons[hit].kind == DECK_KIND_FOLDER) {
                changed();
            } else if (!C->attached) {
                p->unavailable = true; /* no pressed look, no INPUT */
            } else {
                p->inputs = true;
                p->id = ++C->press_counter;
                memcpy(p->page, P->id, sizeof p->page);
                memcpy(p->bid, C->lay.buttons[hit].id, sizeof p->bid);
                send_input(DECK_EV_DOWN, now);
                changed();
            }
        }
    }
    unlock();
}

void deck_core_touch_move(int x, int y, uint32_t now)
{
    if (!C) return;
    lock();
    advance(now);
    if (C->press.phase != PH_NONE && !inside(&C->press.rect, x, y)) press_cancel(now, true);
    unlock();
}

void deck_core_touch_up(int x, int y, uint32_t now)
{
    if (!C) return;
    lock();
    advance(now);
    press_t *p = &C->press;
    if (p->phase != PH_NONE) {
        if (!inside(&p->rect, x, y)) {
            press_cancel(now, true);
        } else {
            press_t done = *p;
            memset(p, 0, sizeof *p);
            changed();
            if (done.back) {
                if (C->stack_n > 1) {
                    C->stack_n--; /* back to the page it was opened from */
                    page_changed();
                }
            } else if (done.unavailable) {
                toast(DECK_TOAST_INFO, DECK_TEXT_NEEDS_COMPUTER, label_shown(done.button), NULL);
            } else if (done.inputs) {
                *p = done;
                send_input(DECK_EV_UP, now);
                if (done.phase == PH_DOWN) wait_add(done.button, done.id, now); /* up is the run event: no long */
                memset(p, 0, sizeof *p);
            } else if (done.button >= 0 && C->lay.buttons[done.button].kind == DECK_KIND_FOLDER) {
                open_page(C->lay.buttons[done.button].target, now);
            }
        }
    }
    unlock();
}

void deck_core_touch_cancel(uint32_t now)
{
    if (!C) return;
    lock();
    advance(now);
    press_cancel(now, true);
    unlock();
}

void deck_core_set_icon_state(int button, uint8_t st)
{
    if (!C) return;
    lock();
    if (button >= 0 && button < C->lay.n_buttons) C->icon_state[button] = (uint8_t)(st + 1);
    unlock();
}

void deck_core_count_removed(uint32_t n)
{
    if (!C) return;
    lock();
    C->icons_removed += n;
    unlock();
}

/* ------------------------------------------------------------------------------------------------ reads */

const char *deck_view_name(uint8_t view)
{
    static const char *const N[] = {"grid", "no_computer", "no_layout"};
    return view < 3 ? N[view] : "grid";
}

const char *deck_icon_state_name(uint8_t st)
{
    static const char *const N[] = {"none", "glyph", "image", "fill", "missing"};
    return st < 5 ? N[st] : "none";
}

static uint8_t view_of(void)
{
    if (has_layout()) return DECK_VIEW_GRID;
    return C->attached ? DECK_VIEW_NO_LAYOUT : DECK_VIEW_NO_COMPUTER;
}

static void build_tile(int b, deck_tile_t *t)
{
    memset(t, 0, sizeof *t);
    t->button = (int16_t)b;
    t->progress = -1;
    t->w = t->h = 1;
    if (b < 0) {
        t->kind = DECK_TILE_BACK;
        t->look = C->press.phase != PH_NONE && C->press.back ? DECK_LOOK_PRESSED : DECK_LOOK_BACK;
        memcpy(t->label, DECK_STR_BACK, sizeof DECK_STR_BACK);
        return;
    }
    const deck_button_t *B = &C->lay.buttons[b];
    const live_t *L = &C->live[b];
    t->kind = B->kind; /* DECK_KIND_* and DECK_TILE_* share 0-2 */
    t->x = B->x;
    t->y = B->y;
    t->w = B->w;
    t->h = B->h;
    memcpy(t->id, B->id, sizeof t->id);
    memcpy(t->label, label_shown(b), sizeof t->label);
    t->hue = (L->set & DECK_LIVE_HUE) ? L->hue : B->hue;
    t->fill = B->fill;
    t->has_bg = B->has_bg;
    t->has_fg = B->has_fg;
    t->bg = B->bg;
    t->fg = B->fg;
    if (L->set & DECK_LIVE_ICON) {
        t->has_icon = true;
        memcpy(t->icon, L->icon, DECK_SHA_LEN);
        t->has_alt = B->has_icon;
        memcpy(t->alt, B->icon, DECK_SHA_LEN);
    } else if (B->has_icon) {
        t->has_icon = true;
        memcpy(t->icon, B->icon, DECK_SHA_LEN);
    }
    if (L->set & DECK_LIVE_BADGE) deck_first_chars(t->badge, sizeof t->badge, L->badge, DECK_BADGE_SHOWN);
    if (B->kind == DECK_KIND_PUSH && (L->set & DECK_LIVE_PROGRESS)) t->progress = L->progress;

    const bool own = B->has_bg || B->has_fg;
    if (B->kind != DECK_KIND_FOLDER && !C->attached) t->look = DECK_LOOK_UNAVAILABLE;
    else if (C->flash[b]) t->look = C->flash[b];
    else if (C->press.phase != PH_NONE && !C->press.back && C->press.button == b && !C->press.unavailable)
        t->look = C->press.phase == PH_LONG ? DECK_LOOK_LONG : DECK_LOOK_PRESSED;
    else if (B->kind == DECK_KIND_TOGGLE)
        t->look = (L->set & DECK_LIVE_ON) && L->on ? (own ? DECK_LOOK_CUSTOM : DECK_LOOK_ON) : DECK_LOOK_OFF;
    else t->look = own ? DECK_LOOK_CUSTOM : DECK_LOOK_IDLE;
}

uint32_t deck_core_rev(void)
{
    if (!C) return 0;
    lock();
    uint32_t r = C->rev;
    unlock();
    return r;
}

static void frame_locked(deck_frame_t *f)
{
    memset(f, 0, sizeof *f);
    f->layout_gen = C->layout_gen;
    f->view = view_of();
    f->attached = C->attached;
    const deck_page_t *P = shown_page();
    if (P) {
        f->folder = shown() > 0;
        f->cols = P->cols;
        f->rows = P->rows;
        if (f->folder) build_tile(-1, &f->tiles[f->n++]);
        for (int i = 0; i < P->n && f->n < DECK_TILES_MAX; i++) build_tile(P->first + i, &f->tiles[f->n++]);
    }
}

void deck_core_frame(deck_frame_t *f)
{
    if (!C) {
        memset(f, 0, sizeof *f);
        return;
    }
    lock();
    frame_locked(f);
    unlock();
}

const deck_layout_t *deck_core_layout(void) { return C ? &C->lay : NULL; }

void deck_core_lost(uint32_t *inputs, uint32_t *presses)
{
    *inputs = *presses = 0;
    if (!C) return;
    lock();
    *inputs = C->inputs_lost;
    *presses = C->presses_lost;
    unlock();
}

void deck_core_dbg(m80_cbor_writer_t *w)
{
    if (!C) {
        m80_cbor_put_null(w);
        return;
    }
    static deck_frame_t f; /* (link task only) */
    lock();
    frame_locked(&f);
    m80_cbor_map_begin(w);
    m80_cbor_put_text(w, "why");
    if (C->lay.why == DECK_WHY_NONE) m80_cbor_put_null(w);
    else m80_cbor_put_text(w, deck_why_name(C->lay.why));
    m80_cbor_kv_text(w, "view", deck_view_name(f.view));
    m80_cbor_kv_bool(w, "attached", C->attached);
    m80_cbor_kv_uint(w, "pages", has_layout() ? C->lay.n_pages : 0);
    m80_cbor_put_text(w, "page");
    if (shown() >= 0) m80_cbor_put_text(w, C->lay.pages[shown()].id);
    else m80_cbor_put_null(w);
    m80_cbor_put_text(w, "stack");
    m80_cbor_array_begin(w);
    for (int i = 0; i < C->stack_n && has_layout(); i++) m80_cbor_put_text(w, C->lay.pages[C->stack[i]].id);
    m80_cbor_array_end(w);
    m80_cbor_put_text(w, "tiles");
    m80_cbor_array_begin(w);
    for (int i = 0; i < f.n; i++) {
        const deck_tile_t *t = &f.tiles[i];
        uint8_t st = DECK_ICON_GLYPH; /* Back: its glyph */
        if (t->button >= 0) {
            uint8_t s = C->icon_state[t->button];
            st = s ? (uint8_t)(s - 1) : (t->has_icon ? DECK_ICON_MISSING : DECK_ICON_NONE);
        }
        m80_cbor_map_begin(w);
        m80_cbor_kv_text(w, "id", t->id);
        m80_cbor_kv_uint(w, "x", t->x);
        m80_cbor_kv_uint(w, "y", t->y);
        m80_cbor_kv_uint(w, "w", t->w);
        m80_cbor_kv_uint(w, "h", t->h);
        m80_cbor_kv_text(w, "kind", deck_tile_kind_name(t->kind));
        m80_cbor_kv_text(w, "look", deck_look_name(t->look));
        m80_cbor_kv_text(w, "label", t->label);
        m80_cbor_kv_uint(w, "hue", t->hue);
        m80_cbor_kv_text(w, "icon", deck_icon_state_name(st));
        m80_cbor_put_text(w, "badge");
        if (t->badge[0]) m80_cbor_put_text(w, t->badge);
        else m80_cbor_put_null(w);
        m80_cbor_put_text(w, "progress");
        if (t->progress >= 0) m80_cbor_put_uint(w, (uint64_t)t->progress);
        else m80_cbor_put_null(w);
        m80_cbor_map_end(w);
    }
    m80_cbor_array_end(w);
    m80_cbor_kv_uint(w, "press", C->press_counter);
    m80_cbor_put_text(w, "waiting");
    m80_cbor_array_begin(w);
    for (int k = 0; k < C->n_wait; k++) {
        m80_cbor_map_begin(w);
        m80_cbor_kv_uint(w, "press", C->wait[k].press);
        m80_cbor_kv_text(w, "button", C->wait[k].button >= 0 ? C->lay.buttons[C->wait[k].button].id : "");
        m80_cbor_kv_bool(w, "running", C->wait[k].running);
        m80_cbor_map_end(w);
    }
    m80_cbor_array_end(w);
    m80_cbor_kv_uint(w, "inputs", C->inputs);
    m80_cbor_kv_uint(w, "acks", C->acks);
    m80_cbor_kv_uint(w, "icons_removed", C->icons_removed);
    m80_cbor_map_end(w);
    unlock();
}
