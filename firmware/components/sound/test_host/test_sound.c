/*
 * Host unit tests of sound's portable part (sound_core.c) against the contract's fixtures
 * (docs/contracts/sound/fixtures/, through the generated sound_fixtures.h):
 *   present.json    every case: the STATE applied, what the entry point and the panel draw
 *   level_bar.json  every case: shown or not, and what
 *   reconcile.json  every case, step by step: the requests sent (payloads byte for byte), the thumb, the drawn mutes,
 *                   the toast -- through the request logic with a fake tick and clock
 * and the device rules of channel.md (each ill-typed key -> ERR 2 naming it, the previous state kept; vol 150 -> 100;
 * a 70-byte name cut to 64 at a character boundary; `on` false hides everything), the 1 s timeout in fake time with an
 * answer after it ignored, the rate limit over a drag, the session (HELLO, link loss), the level bar's hold, the
 * slider's arithmetic (slider.md's examples), dbg.sound and the glyphs. Channel 9 on the wire: test_sound_chan.c.
 */
#include "tiny_test.h"
#include "m80_frame.h"
#include "sound_core.h"
#include "sound_fake.h"
#include "sound_fixtures.h"
#include "sound_icons.h"

static const char *str_or(const char *s) { return s ? s : "(null)"; }
#define CHECK_OPT_STR(a, b) CHECK_STR(str_or(a), str_or(b))

/* ------------------------------------------------------------------------------------------------ present.json */
static void present_case(const sound_fix_present_t *c)
{
    {
        fake_setup();
        CHECK_EQ_INT(apply_state(item_of(c->cbor, c->len)), 0);
        sound_view_t v;
        sound_core_view(&v);
        sound_look_t L;
        sound_view_look(&v, &L);
        CHECK(L.visible == !c->hidden);
        if (c->hidden) return;
        CHECK_OPT_STR(L.speaker, c->speaker);
        CHECK_OPT_STR(L.mic, c->mic);
        CHECK_OPT_STR(L.name, c->out_name);
        CHECK_STR(L.value, c->value);
        CHECK(L.slider == c->slider);
        CHECK(!L.slider == c->no_volume_line);
        if (c->slider) {
            CHECK_EQ_INT(L.level, c->level);
            CHECK(L.lit_off == c->lit_off);
        }
        CHECK(L.mute_enabled == c->mute_enabled);
        CHECK_OPT_STR(L.mute_glyph, c->mute_glyph);
        CHECK_OPT_STR(L.mic_glyph, c->mic_glyph);
        CHECK_OPT_STR(L.mic_title, c->mic_title);
        CHECK_OPT_STR(L.mic_status, c->mic_status);
        CHECK_OPT_STR(L.mic_button, c->mic_button);
        if (c->mic_button_enabled >= 0) CHECK((L.mic_button != NULL) == (c->mic_button_enabled == 1));
        if (c->mic_in_use >= 0) CHECK(L.mic_in_use == (c->mic_in_use == 1));
    }
}

static void test_sound_present_fixture(void)
{
    for (int i = 0; i < SOUND_FIX_PRESENT_N; i++) {
        const int f0 = tt_failures;
        present_case(&SOUND_FIX_PRESENT[i]);
        if (tt_failures != f0) fprintf(stderr, "    in present.json case %s\n", SOUND_FIX_PRESENT[i].name);
    }
}

/* The colours of the design's tables (sound-entry.md, sound-panel.md "Microphone row"). */
static void test_sound_look_inks(void)
{
    sound_look_t L;
    sound_look(true, "x", 50, 0, true, 0, 1, &L);          /* in use, not muted */
    CHECK(L.speaker_ink == SOUND_INK_TEXT_2 && L.mic_ink == SOUND_INK_WARN);
    CHECK(L.mic_glyph_ink == SOUND_INK_WARN && L.mic_status_ink == SOUND_INK_WARN && L.value_ink == SOUND_INK_TEXT);
    CHECK(!L.value_mono);
    sound_look(true, "x", 50, 1, true, 1, 1, &L);          /* output muted; in use and muted */
    CHECK(L.speaker_ink == SOUND_INK_MUTED && L.mic_ink == SOUND_INK_MUTED && L.value_ink == SOUND_INK_MUTED);
    CHECK(L.value_mono && L.mic_glyph_ink == SOUND_INK_MUTED && L.mic_status_ink == SOUND_INK_MUTED);
    sound_look(true, "x", 50, 0, true, 0, 0, &L);          /* not in use, not muted */
    CHECK(L.mic_glyph_ink == SOUND_INK_TEXT_2 && L.mic_status_ink == SOUND_INK_MUTED);
    sound_look(true, "x", 50, 0, true, 0, -1, &L);         /* cannot tell: no status line, mic in text-2, MUTE */
    CHECK(L.mic_status == NULL && L.mic_glyph_ink == SOUND_INK_TEXT_2 && L.mic == NULL);
    CHECK_STR(L.mic_button, "MUTE");
    sound_look(true, "x", -1, -1, false, -1, -1, &L);      /* no volume, no mute control, no microphone */
    CHECK(L.value_ink == SOUND_INK_MUTED && !L.mute_enabled && !L.slider && L.mic_glyph_ink == SOUND_INK_MUTED);
    CHECK_STR(L.value, "\xE2\x80\x94");
}

/* ------------------------------------------------------------------------------------------------ level_bar.json */
static void lb_case(const sound_fix_lb_t *c)
{
    {
        sound_state_t prev, now;
        const char *bad;
        if (c->has_prev) CHECK_EQ_INT(sound_state_parse(item_of(c->prev, c->prev_len), &prev, &bad), 0);
        CHECK_EQ_INT(sound_state_parse(item_of(c->now, c->now_len), &now, &bad), 0);
        const sound_lb_ctx_t ctx = {
            .panel_open = c->panel_open, .display = c->display, .pager_started = c->pager_started};
        sound_lb_t lb;
        const bool shown = sound_level_bar(c->has_prev ? &prev : NULL, &now, &ctx, &lb);
        CHECK(shown == c->shown);
        if (!shown || !c->shown) return;
        CHECK_STR(lb.glyph, c->glyph);
        CHECK(lb.bar == c->bar);
        if (c->bar) {
            CHECK_EQ_INT(lb.level, c->level);
            CHECK(lb.lit_off == c->lit_off);
        }
        CHECK_STR(lb.value, c->value);
        CHECK_EQ_INT(SOUND_HUD_MS, c->hold_ms);
    }
}

static void test_sound_level_bar_fixture(void)
{
    for (int i = 0; i < SOUND_FIX_LB_N; i++) {
        const int f0 = tt_failures;
        lb_case(&SOUND_FIX_LB[i]);
        if (tt_failures != f0) fprintf(stderr, "    in level_bar.json case %s\n", SOUND_FIX_LB[i].name);
    }
}

/* The level bar through the device: a STATE of the session shows it for 2 s (updated in place), the first STATE of a
 * session never; the context is read at the STATE; `on` false and a HELLO take it away at once. */
static void test_sound_level_bar_in_the_core(void)
{
    fake_setup();
    pl_t p;
    sound_view_t v;
    pl_full(&p);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    sound_core_view(&v);
    CHECK(!v.lb_on);                                        /* the first STATE of a session */
    pl_begin(&p);
    m80_cbor_kv_bool(&p.w, "on", true);
    m80_cbor_kv_bool(&p.w, "hud", true);
    m80_cbor_kv_uint(&p.w, "vol", 56);
    m80_cbor_kv_bool(&p.w, "muted", false);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    sound_core_view(&v);
    CHECK(v.lb_on && v.lb_until == F.now + 2000);
    CHECK_STR(v.lb.value, "56%");
    const uint32_t g = v.lb_gen;
    F.now += 1500;
    pl_begin(&p);
    m80_cbor_kv_bool(&p.w, "on", true);
    m80_cbor_kv_bool(&p.w, "hud", true);
    m80_cbor_kv_uint(&p.w, "vol", 60);                       /* updated in place, the hold restarts */
    m80_cbor_kv_bool(&p.w, "muted", false);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    sound_core_view(&v);
    CHECK(v.lb_on && v.lb_until == F.now + 2000 && v.lb_gen == g + 1);
    CHECK_STR(v.lb.value, "60%");
    F.lb.panel_open = true;                                  /* the panel open: the panel shows it instead */
    pl_begin(&p);
    m80_cbor_kv_bool(&p.w, "on", true);
    m80_cbor_kv_bool(&p.w, "hud", true);
    m80_cbor_kv_uint(&p.w, "vol", 70);
    m80_cbor_kv_bool(&p.w, "muted", false);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    sound_core_view(&v);
    CHECK(v.lb_gen == g + 1);
    F.lb.panel_open = false;
    pl_begin(&p);
    m80_cbor_kv_bool(&p.w, "on", false);                     /* off: it leaves at once */
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    sound_core_view(&v);
    CHECK(!v.lb_on);
    pl_full(&p);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);                /* after an off STATE: no previous with `on` */
    sound_core_view(&v);
    CHECK(!v.lb_on);
    pl_begin(&p);
    m80_cbor_kv_bool(&p.w, "on", true);
    m80_cbor_kv_bool(&p.w, "hud", true);
    m80_cbor_kv_uint(&p.w, "vol", 50);
    m80_cbor_kv_bool(&p.w, "muted", true);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    sound_core_view(&v);
    CHECK(v.lb_on);
    CHECK_STR(v.lb.value, "MUTED");
    CHECK_STR(v.lb.glyph, "volx");
    sound_core_hello();                                      /* a HELLO: it leaves */
    sound_core_view(&v);
    CHECK(!v.lb_on);
    sound_core_lb_leave();                                   /* (a toast took the box: nothing to leave) */
    sound_core_view(&v);
    CHECK(!v.lb_on);
}

/* ------------------------------------------------------------------------------------------------ reconcile.json */
static int s_step;

static void reconcile_case(const sound_fix_case_t *c)
{
    {
        fake_setup();
        s_step = -1;
        CHECK_EQ_INT(apply_state(item_of(c->start, c->start_len)), 0);
        for (int s = 0; s < c->n; s++) {
            const sound_fix_step_t *st = &c->steps[s];
            s_step = s;
            const int reqs0 = F.n_reqs, toasts0 = F.n_toasts;
            static const uint16_t METH[3] = {SOUND_M_SET_VOLUME, SOUND_M_SET_MUTE, SOUND_M_SET_MIC_MUTE};
            switch (st->op) {
            case SFX_STATE: CHECK_EQ_INT(apply_state(item_of(st->cbor, st->len)), 0); break;
            case SFX_DOWN: sound_core_down(st->arg); break;
            case SFX_MOVE: sound_core_move(st->arg); break;
            case SFX_UP: sound_core_up(); break;
            case SFX_TAP: sound_core_tap(st->arg); break;
            case SFX_TICK: sound_core_tick(); break;   /* (the fake clock stands still: no 1 s timeout here) */
            case SFX_ANSWER:
                sound_core_answer(fake_token_of(METH[st->arg]), M80_KIND_RSP, st->cbor, st->len);
                break;
            case SFX_ERR: {
                static const uint8_t ERR[] = {0xA2, 0x64, 'c', 'o', 'd', 'e', 0x02,
                                              0x63, 'm',  's',  'g', 0x63, 'v', 'o', 'l'};
                sound_core_answer(fake_token_of(METH[st->arg]), M80_KIND_ERR, ERR, sizeof ERR);
                break;
            }
            case SFX_TIMEOUT: sound_core_answer(fake_token_of(METH[st->arg]), -1, NULL, 0); break;
            case SFX_HELLO: sound_core_hello(); break;
            default: CHECK(0);
            }
            /* sent at this step, in method order, payloads byte for byte */
            CHECK_EQ_INT(F.n_reqs - reqs0, st->n_sent);
            for (int k = 0; k < st->n_sent && reqs0 + k < F.n_reqs; k++) {
                CHECK_EQ_INT(F.req[reqs0 + k].method, st->sent[k].method);
                CHECK_MEM(F.req[reqs0 + k].payload, F.req[reqs0 + k].n, st->sent[k].payload, st->sent[k].len);
                CHECK_EQ_INT(F.req[reqs0 + k].timeout, 1000);
            }
            int vol, muted, mic_muted;
            sound_core_shown(&vol, &muted, &mic_muted);
            CHECK_EQ_INT(vol, st->vol);
            CHECK_EQ_INT(muted, st->muted);
            CHECK_EQ_INT(mic_muted, st->mic_muted);
            if (st->toast) {
                CHECK_EQ_INT(F.n_toasts - toasts0, 1);
                if (F.n_toasts > toasts0) CHECK_STR(F.toast[toasts0], st->toast);
            } else {
                CHECK_EQ_INT(F.n_toasts - toasts0, 0);
            }
        }
    }
}

static void test_sound_reconcile_fixture(void)
{
    for (int i = 0; i < SOUND_FIX_RECONCILE_N; i++) {
        const int f0 = tt_failures;
        reconcile_case(&SOUND_FIX_RECONCILE[i]);
        if (tt_failures != f0)
            fprintf(stderr, "    in reconcile.json case \"%s\", step %d\n", SOUND_FIX_RECONCILE[i].name, s_step);
    }
}

/* ------------------------------------------------------------------------------------------------ device rules */
static void check_err(void (*add)(pl_t *), const char *key)
{
    fake_setup();
    pl_t p;
    pl_full(&p);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    sound_view_t before, after;
    sound_core_view(&before);
    add(&p);
    const char *bad = NULL;
    CHECK_EQ_INT(sound_core_state(pl_end(&p), &bad), M80_ERR_BAD_PAYLOAD);
    CHECK(bad != NULL);
    CHECK_STR(bad ? bad : "", key);
    sound_core_view(&after);                                 /* the previous state stays */
    CHECK(memcmp(&before.st, &after.st, sizeof before.st) == 0 && before.gen == after.gen);
}

static void bad_on(pl_t *p) { pl_begin(p); m80_cbor_kv_uint(&p->w, "on", 1); }
static void no_on(pl_t *p) { pl_begin(p); m80_cbor_kv_uint(&p->w, "vol", 1); }
static void bad_hud(pl_t *p) { pl_begin(p); m80_cbor_kv_bool(&p->w, "on", true); m80_cbor_kv_text(&p->w, "hud", "y"); }
static void bad_name(pl_t *p) { pl_begin(p); m80_cbor_kv_bool(&p->w, "on", true); m80_cbor_kv_uint(&p->w, "name", 3); }
static void bad_name_utf8(pl_t *p)
{
    pl_begin(p);
    m80_cbor_kv_bool(&p->w, "on", true);
    m80_cbor_put_text(&p->w, "name");
    m80_cbor_put_textn(&p->w, "\xC3\x28", 2);
}
static void bad_vol(pl_t *p) { pl_begin(p); m80_cbor_kv_bool(&p->w, "on", true); m80_cbor_kv_bool(&p->w, "vol", true); }
static void neg_vol(pl_t *p) { pl_begin(p); m80_cbor_kv_bool(&p->w, "on", true); m80_cbor_kv_int(&p->w, "vol", -5); }
static void bad_muted(pl_t *p)
{
    pl_begin(p);
    m80_cbor_kv_bool(&p->w, "on", true);
    m80_cbor_kv_uint(&p->w, "muted", 0);
}
static void bad_mic(pl_t *p) { pl_begin(p); m80_cbor_kv_bool(&p->w, "on", true); m80_cbor_kv_text(&p->w, "mic", "no"); }
static void bad_mic_muted(pl_t *p)
{
    pl_begin(p);
    m80_cbor_kv_bool(&p->w, "on", true);
    m80_cbor_kv_bool(&p->w, "mic", true);
    m80_cbor_put_text(&p->w, "mic_muted");
    m80_cbor_put_null(&p->w);
}
static void bad_mic_use(pl_t *p)
{
    pl_begin(p);
    m80_cbor_kv_bool(&p->w, "on", true);
    m80_cbor_kv_uint(&p->w, "mic_use", 1);
}

static void test_sound_state_errors(void)
{
    check_err(bad_on, "on");
    check_err(no_on, "on");
    check_err(bad_hud, "hud");
    check_err(bad_name, "name");
    check_err(bad_name_utf8, "name");
    check_err(bad_vol, "vol");
    check_err(neg_vol, "vol");
    check_err(bad_muted, "muted");
    check_err(bad_mic, "mic");
    check_err(bad_mic_muted, "mic_muted");
    check_err(bad_mic_use, "mic_use");                      /* (named even without a microphone) */
    /* not a map */
    fake_setup();
    static const uint8_t ARR[] = {0x80};
    const char *bad = NULL;
    CHECK_EQ_INT(sound_core_state(item_of(ARR, sizeof ARR), &bad), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(bad, "on");
}

static void test_sound_state_rules(void)
{
    fake_setup();
    pl_t p;
    sound_view_t v;
    /* vol 150 -> 100; unknown keys ignored */
    pl_begin(&p);
    m80_cbor_kv_bool(&p.w, "on", true);
    m80_cbor_kv_uint(&p.w, "vol", 150);
    m80_cbor_kv_text(&p.w, "output_id", "later");
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    sound_core_view(&v);
    CHECK_EQ_INT(v.st.vol, 100);
    CHECK_EQ_INT(v.vol_shown, 100);
    CHECK(!v.st.has_name && v.st.muted == -1 && !v.st.mic && !v.st.hud);
    /* a 70-byte ASCII name is cut to 64; a name of 'x' + 40 x U+00E9 (81 bytes) to 63 (a character boundary) */
    char name[96];
    memset(name, 'A', 70);
    name[70] = '\0';
    pl_begin(&p);
    m80_cbor_kv_bool(&p.w, "on", true);
    m80_cbor_kv_text(&p.w, "name", name);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    sound_core_view(&v);
    CHECK_EQ_INT((long long)strlen(v.st.name), 64);
    name[0] = 'x';
    for (int i = 0; i < 40; i++) name[1 + 2 * i] = (char)0xC3, name[2 + 2 * i] = (char)0xA9;
    name[81] = '\0';
    pl_begin(&p);
    m80_cbor_kv_bool(&p.w, "on", true);
    m80_cbor_kv_text(&p.w, "name", name);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    sound_core_view(&v);
    CHECK_EQ_INT((long long)strlen(v.st.name), 63);
    CHECK(sound_utf8_valid(v.st.name, strlen(v.st.name)));
    /* mic false: mic_muted and mic_use ignored */
    pl_begin(&p);
    m80_cbor_kv_bool(&p.w, "on", true);
    m80_cbor_kv_bool(&p.w, "mic", false);
    m80_cbor_kv_bool(&p.w, "mic_muted", true);
    m80_cbor_kv_bool(&p.w, "mic_use", true);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    sound_core_view(&v);
    CHECK(v.st.mic_muted == -1 && v.st.mic_use == -1 && v.mic_muted == -1);
    /* on false hides everything (every other key ignored, even ill-typed ones) */
    pl_begin(&p);
    m80_cbor_kv_bool(&p.w, "on", false);
    m80_cbor_kv_uint(&p.w, "hud", 7);
    m80_cbor_kv_uint(&p.w, "vol", 40);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    sound_core_view(&v);
    sound_look_t L;
    sound_view_look(&v, &L);
    CHECK(!L.visible && v.applied && !v.st.on && v.vol == -1 && v.muted == -1);
    /* and nothing can be asked then */
    sound_core_down(30);
    sound_core_tap(SOUND_CTL_MUTED);
    sound_core_tick();
    CHECK_EQ_INT(F.n_reqs, 0);
}

/* ------------------------------------------------------------------------------------------------ timing */
/* 1 s without an answer: "Volume failed: no reply", the thumb back to the computer's level; the answer after it is
 * ignored; measured in fake time (not one millisecond early). */
static void test_sound_timeout_in_fake_time(void)
{
    fake_setup();
    pl_t p;
    pl_full(&p);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    sound_core_down(20);
    sound_core_up();
    sound_core_tick();
    CHECK_EQ_INT(F.n_reqs, 1);
    int vol, muted, mic;
    sound_core_shown(&vol, &muted, &mic);
    CHECK_EQ_INT(vol, 20);
    F.now += 999;
    sound_core_tick();
    CHECK_EQ_INT(F.n_toasts, 0);
    sound_core_shown(&vol, &muted, &mic);
    CHECK_EQ_INT(vol, 20);
    F.now += 1;
    sound_core_tick();
    CHECK_EQ_INT(F.n_toasts, 1);
    CHECK_STR(F.toast[0], "Volume failed: no reply");
    sound_core_shown(&vol, &muted, &mic);
    CHECK_EQ_INT(vol, 50);
    static const uint8_t OK20[] = {0xA3, 0x62, 'o', 'k', 0xF5, 0x63, 'v', 'o', 'l', 0x14,
                                   0x65, 'm',  'u', 't', 'e',  'd',  0xF4};
    sound_core_answer(F.req[0].token, M80_KIND_RSP, OK20, sizeof OK20);   /* late: ignored */
    sound_core_shown(&vol, &muted, &mic);
    CHECK_EQ_INT(vol, 50);
    CHECK_EQ_INT(F.n_toasts, 1);
    /* the link's own timeout callback (kind -1) for the same request does nothing more */
    sound_core_answer(F.req[0].token, -1, NULL, 0);
    CHECK_EQ_INT(F.n_toasts, 1);
    /* a mute tap times out as "Mute failed: no reply"; the mic's as "Mic mute failed: no reply" */
    sound_core_tap(SOUND_CTL_MUTED);
    sound_core_tap(SOUND_CTL_MIC_MUTED);
    sound_core_tick();
    CHECK_EQ_INT(F.n_reqs, 3);
    F.now += 1000;
    sound_core_tick();
    CHECK_EQ_INT(F.n_toasts, 3);
    CHECK_STR(F.toast[1], "Mute failed: no reply");
    CHECK_STR(F.toast[2], "Mic mute failed: no reply");
}

/* The computer's echo of SET_VOLUME request i (vol as asked, mute off). */
static void echo_volume(int i)
{
    uint8_t b[32];
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, b, sizeof b);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bool(&w, "ok", true);
    m80_cbor_kv_uint(&w, "vol", F.req[i].payload[F.req[i].n - 1]);   /* {"vol": v}: v >= 24 is 0x18 v */
    m80_cbor_kv_bool(&w, "muted", false);
    m80_cbor_map_end(&w);
    sound_core_answer(F.req[i].token, M80_KIND_RSP, b, (size_t)m80_cbor_writer_finish(&w));
}

/* A drag from 50 to 80 over 1 s, a finger event every 16 ms and a tick every 100 ms, the computer echoing in 30 ms: at
 * most 1 + 1000 / 100 requests, 100 ms apart at least, the last one carrying 80. */
static void test_sound_rate_limit_over_a_drag(void)
{
    fake_setup();
    pl_t p;
    pl_full(&p);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    uint32_t next_tick = F.now;
    int answered = 0;
    const uint32_t t0 = F.now;
    sound_core_down(50);
    for (uint32_t t = 0; t <= 1000; t += 2) {
        if (t % 16 == 0) sound_core_move(50 + (int)(30 * t / 1000));
        if (t == 1000) sound_core_move(80);
        if (F.now >= next_tick) {
            sound_core_tick();
            next_tick += 100;
        }
        if (answered < F.n_reqs && F.now - F.req[answered].t >= 30) echo_volume(answered++);
        F.now += 2;
    }
    const int during = F.n_reqs;
    sound_core_up();
    for (int i = 0; i < 4; i++) {
        sound_core_tick();
        F.now += 100;
        while (answered < F.n_reqs) echo_volume(answered++);
    }
    CHECK(during <= 1 + 1000 / 100);
    CHECK(F.n_reqs >= 2 && F.n_reqs <= 1 + (int)((F.now - t0) / 100));
    for (int i = 1; i < F.n_reqs; i++) CHECK(F.req[i].t - F.req[i - 1].t >= 100);
    CHECK_EQ_INT(F.req[F.n_reqs - 1].payload[F.req[F.n_reqs - 1].n - 1], 80);
    int vol, muted, mic;
    sound_core_shown(&vol, &muted, &mic);
    CHECK_EQ_INT(vol, 80);
    CHECK_EQ_INT(F.n_toasts, 0);
}

/* ------------------------------------------------------------------------------------------------ the session */
static void test_sound_session(void)
{
    fake_setup();
    pl_t p;
    sound_view_t v;
    sound_core_view(&v);
    CHECK(!v.applied);                                       /* nothing before the first STATE */
    pl_full(&p);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    sound_core_view(&v);
    const uint32_t s0 = v.session;
    CHECK(v.applied && v.st.on);
    /* a request waits, the link goes: the state is discarded, nothing is sent, answers are ignored */
    sound_core_down(70);
    sound_core_tick();
    CHECK_EQ_INT(F.n_reqs, 1);
    sound_core_move(80);
    F.linked = false;
    sound_core_tick();
    CHECK_EQ_INT(F.n_reqs, 1);
    sound_core_view(&v);
    CHECK(!v.applied && !v.st.on && v.session == s0 + 1 && v.vol_shown == -1);
    const uint32_t g = v.gen;
    sound_core_tick();                                       /* discarded once, not at every tick */
    sound_core_view(&v);
    CHECK(v.gen == g && v.session == s0 + 1);
    static const uint8_t OK70[] = {0xA3, 0x62, 'o', 'k', 0xF5, 0x63, 'v', 'o', 'l', 0x18, 70,
                                   0x65, 'm',  'u', 't', 'e',  'd',  0xF4};
    sound_core_answer(F.req[0].token, M80_KIND_RSP, OK70, sizeof OK70);
    sound_core_view(&v);
    CHECK(v.vol == -1 && F.n_toasts == 0);
    /* linked again, a STATE: a new session's first state */
    F.linked = true;
    pl_full(&p);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    sound_core_view(&v);
    CHECK(v.applied && v.vol == 50 && !v.lb_on);
    /* a HELLO */
    sound_core_tap(SOUND_CTL_MUTED);
    sound_core_hello();
    sound_core_tick();
    CHECK_EQ_INT(F.n_reqs, 1);
    sound_core_view(&v);
    CHECK(!v.applied && v.session == s0 + 2);
    /* a request the link cannot take waits for the next tick */
    pl_full(&p);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    F.refuse_requests = true;
    sound_core_tap(SOUND_CTL_MUTED);
    sound_core_tick();
    CHECK_EQ_INT(F.n_reqs, 1);
    F.refuse_requests = false;
    sound_core_tick();
    CHECK_EQ_INT(F.n_reqs, 2);
    CHECK_EQ_INT(F.req[1].method, SOUND_M_SET_MUTE);
}

/* ------------------------------------------------------------------------------------------------ the slider */
static void test_sound_slider_arithmetic(void)
{
    /* slider.md: at 62 % on the 348 px bar the thumb spans band x 212 to 224 (centre 218); at 70 % on 448: 312-324 */
    CHECK_EQ_INT(sound_thumb_x(62, 348, false), 218);
    CHECK_EQ_INT(sound_thumb_x(70, 448, false), 318);
    CHECK_EQ_INT(sound_bar_lit(62, 24), 15);
    CHECK_EQ_INT(sound_bar_lit(70, 24), 17);                 /* bar.md's examples */
    CHECK_EQ_INT(sound_bar_lit(12, 24), 3);
    CHECK_EQ_INT(sound_bar_lit(31, 24), 7);
    CHECK_EQ_INT(sound_bar_lit(1, 24), 1);
    CHECK_EQ_INT(sound_bar_lit(99, 24), 23);
    CHECK_EQ_INT(sound_bar_lit(0, 24), 0);
    CHECK_EQ_INT(sound_bar_lit(100, 24), 24);
    /* clamped to 6 px from each end */
    CHECK_EQ_INT(sound_thumb_x(0, 348, false), 6);
    CHECK_EQ_INT(sound_thumb_x(100, 348, false), 342);
    CHECK_EQ_INT(sound_thumb_x(0, 348, true), 6);
    CHECK_EQ_INT(sound_thumb_x(100, 348, true), 342);
    CHECK_EQ_INT(sound_thumb_x(50, 348, true), 174);
    /* segments: 24 of 348 px, the last ending at 348 */
    int x0, x1;
    sound_bar_segment(0, 24, 348, &x0, &x1);
    CHECK(x0 == 0 && x1 == 10);
    sound_bar_segment(23, 24, 348, &x0, &x1);
    CHECK_EQ_INT(x1, 348);
    /* the solid fill: at least the height above 0 */
    CHECK_EQ_INT(sound_bar_fill(1, 348, 20), 20);
    CHECK_EQ_INT(sound_bar_fill(50, 348, 20), 174);
    CHECK_EQ_INT(sound_bar_fill(0, 348, 20), 0);
    /* the finger: round((x - 100) / 348 x 100), clamped */
    CHECK_EQ_INT(sound_slider_value(0, 348), 0);
    CHECK_EQ_INT(sound_slider_value(-20, 348), 0);
    CHECK_EQ_INT(sound_slider_value(348, 348), 100);
    CHECK_EQ_INT(sound_slider_value(400, 348), 100);
    CHECK_EQ_INT(sound_slider_value(174, 348), 50);
    CHECK_EQ_INT(sound_slider_value(278, 348), 80);          /* 79.89 */
    CHECK_EQ_INT(sound_slider_value(174 + 2, 348), 51);      /* 50.57 */
}

/* ------------------------------------------------------------------------------------------------ dbg.sound */
static void test_sound_dbg(void)
{
    fake_setup();
    uint8_t buf[512];
    m80_cbor_writer_t w;
    m80_cbor_item_t d, v;
    bool b;
    uint64_t u;
    char t[32];
    m80_cbor_writer_init(&w, buf, sizeof buf);
    sound_core_dbg(&w);
    CHECK(m80_cbor_parse(buf, (size_t)m80_cbor_writer_finish(&w), &d));
    static const char *const KEYS[] = {"on",      "hud",   "name",      "vol",   "muted", "mic",
                                       "mic_muted", "mic_use", "thumb", "pending", "entry", "mic_glyph",
                                       "panel",   "row",   "level_bar", "states", "requests"};
    CHECK_EQ_INT(m80_cbor_count(d), (int)(sizeof KEYS / sizeof KEYS[0]));
    for (size_t i = 0; i < sizeof KEYS / sizeof KEYS[0]; i++) CHECK(m80_cbor_map_get(d, KEYS[i], &v));
    m80_cbor_map_get(d, "entry", &v);
    CHECK(m80_cbor_get_text_buf(v, t, sizeof t));
    CHECK_STR(t, "hidden");
    m80_cbor_map_get(d, "name", &v);
    CHECK(m80_cbor_type(v) == M80_CBOR_SIMPLE);              /* null */
    /* a state, a drag, a request in flight, a tap waiting */
    pl_t p;
    pl_begin(&p);
    m80_cbor_kv_bool(&p.w, "on", true);
    m80_cbor_kv_bool(&p.w, "hud", true);
    m80_cbor_kv_text(&p.w, "name", "MacBook Pro Speakers");
    m80_cbor_kv_uint(&p.w, "vol", 50);
    m80_cbor_kv_bool(&p.w, "muted", true);
    m80_cbor_kv_bool(&p.w, "mic", true);
    m80_cbor_kv_bool(&p.w, "mic_muted", false);
    m80_cbor_kv_bool(&p.w, "mic_use", true);
    CHECK_EQ_INT(apply_state(pl_end(&p)), 0);
    sound_core_down(64);
    sound_core_tick();
    sound_core_tap(SOUND_CTL_MIC_MUTED);
    sound_ui_diag_t ui = {.panel = true};
    snprintf(ui.row, sizeof ui.row, "screen_brightness");
    sound_core_ui_diag_set(&ui);
    m80_cbor_writer_init(&w, buf, sizeof buf);
    sound_core_dbg(&w);
    CHECK(m80_cbor_parse(buf, (size_t)m80_cbor_writer_finish(&w), &d));
    m80_cbor_map_get(d, "on", &v);
    CHECK(m80_cbor_get_bool(v, &b) && b);
    m80_cbor_map_get(d, "name", &v);
    CHECK(m80_cbor_get_text_buf(v, t, sizeof t));
    CHECK_STR(t, "MacBook Pro Speakers");
    m80_cbor_map_get(d, "vol", &v);
    CHECK(m80_cbor_get_uint(v, &u) && u == 50);
    m80_cbor_map_get(d, "thumb", &v);
    CHECK(m80_cbor_get_uint(v, &u) && u == 64);
    m80_cbor_map_get(d, "entry", &v);
    CHECK(m80_cbor_get_text_buf(v, t, sizeof t));
    CHECK_STR(t, "volx");
    m80_cbor_map_get(d, "mic_glyph", &v);
    CHECK(m80_cbor_get_text_buf(v, t, sizeof t));
    CHECK_STR(t, "mic");
    m80_cbor_map_get(d, "pending", &v);
    CHECK_EQ_INT(m80_cbor_count(v), 2);
    m80_cbor_item_t e;
    CHECK(m80_cbor_array_at(v, 0, &e) && m80_cbor_get_text_buf(e, t, sizeof t));
    CHECK_STR(t, "volume");
    CHECK(m80_cbor_array_at(v, 1, &e) && m80_cbor_get_text_buf(e, t, sizeof t));
    CHECK_STR(t, "mic_mute");
    m80_cbor_map_get(d, "row", &v);
    CHECK(m80_cbor_get_text_buf(v, t, sizeof t));
    CHECK_STR(t, "screen_brightness");
    m80_cbor_map_get(d, "panel", &v);
    CHECK(m80_cbor_get_bool(v, &b) && b);
    m80_cbor_map_get(d, "level_bar", &v);
    CHECK(m80_cbor_type(v) == M80_CBOR_SIMPLE);
    m80_cbor_map_get(d, "states", &v);
    CHECK(m80_cbor_get_uint(v, &u) && u == 1);
    m80_cbor_map_get(d, "requests", &v);
    CHECK(m80_cbor_get_uint(v, &u) && u == 1);
}

/* ------------------------------------------------------------------------------------------------ glyphs */
static void test_sound_glyphs(void)
{
    static const char *const NAMES[] = {"volu", "volx", "mic", "micoff"};
    for (int i = 0; i < 4; i++)
        for (int s = 20; s <= 28; s += 8) {
            const sound_icon_t *g = sound_icon_find(NAMES[i], s);
            CHECK(g != NULL);
            CHECK_EQ_INT(g->size, s);
            int ink = 0;
            for (int k = 0; k < s * s; k++) ink += g->a8[k] > 128;
            CHECK(ink > s && ink < s * s / 2);               /* a stroke glyph: some ink, mostly clear */
        }
    CHECK(sound_icon_find("sun", 20) != NULL);
    CHECK(sound_icon_find("volu", 24) == NULL);
    CHECK(sound_icon_find("play", 28) == NULL);
}

TT_SUITE(run_sound_tests, 1000)
{
    RUN(test_sound_present_fixture);
    RUN(test_sound_look_inks);
    RUN(test_sound_level_bar_fixture);
    RUN(test_sound_level_bar_in_the_core);
    RUN(test_sound_reconcile_fixture);
    RUN(test_sound_state_errors);
    RUN(test_sound_state_rules);
    RUN(test_sound_timeout_in_fake_time);
    RUN(test_sound_rate_limit_over_a_drag);
    RUN(test_sound_session);
    RUN(test_sound_slider_arithmetic);
    RUN(test_sound_dbg);
    RUN(test_sound_glyphs);
    sound_core_init(NULL);
}
