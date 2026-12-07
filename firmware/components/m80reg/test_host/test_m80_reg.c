/* The registry (m80_reg.c): orderings, DEFAULT overrides, HELLO caps, settings dispatch, hooks, conflicts.
 * Each test runs on an empty registry swapped in for the global one (RUN_ISOLATED), so the registrations of
 * other components linked into the host tests never interfere. */
#include <stdlib.h>
#include "tiny_test.h"
#include "m80_reg.h"

static void run_isolated(const char *name, tt_fn fn)
{
    m80_reg_state_t saved;
    memset(&saved, 0, sizeof saved);
    m80_reg_swap_state(&saved); /* the global registry is now empty */
    tt_run(name, fn);
    m80_reg_swap_state(&saved); /* restored */
}
#define RUN_ISOLATED(fn) run_isolated(#fn, fn)

static int h_a(void *c, const m80_msg_t *m, m80_reply_t *r) { (void)c; (void)m; (void)r; return 0; }
static int h_b(void *c, const m80_msg_t *m, m80_reply_t *r) { (void)c; (void)m; (void)r; return 0; }

static m80_reg_channel_t chan(const char *id, uint8_t prio, uint8_t ch, const char *name, m80_handler_t h, const char *cap)
{
    m80_reg_channel_t c = { NULL, id, prio, ch, name, h, NULL, cap };
    return c;
}

/* ------------------------------------------------------------------------------------------------ channels */

static void test_reg_channels_sorted_and_defaults_overridden(void)
{
    /* registration order is deliberately scrambled: constructors run in link order */
    static m80_reg_channel_t plugins_stub, files_real, control, files_stub, system_;
    plugins_stub = chan("plugins_stub", M80_REG_PRIO_DEFAULT, 3, "plugins (stub)", h_a, NULL);
    files_real = chan("files", M80_REG_PRIO_NORMAL, 2, "files", h_b, "files");
    control = chan("control", M80_REG_PRIO_NORMAL, 0, "control", h_a, NULL);
    files_stub = chan("files_stub", M80_REG_PRIO_DEFAULT, 2, "files (stub)", h_a, NULL);
    system_ = chan("system", M80_REG_PRIO_NORMAL, 1, "system", h_a, "stats");
    m80_reg_add_channel(&plugins_stub);
    m80_reg_add_channel(&files_real);
    m80_reg_add_channel(&control);
    m80_reg_add_channel(&files_stub);
    m80_reg_add_channel(&system_);

    const uint8_t want[] = { 0, 1, 2, 3 };
    size_t n = 0;
    for (const m80_reg_channel_t *c = m80_reg_channels(); c; c = m80_reg_channel_next(c), n++) {
        CHECK(n < sizeof want);
        CHECK_EQ_INT(c->chan, want[n]);
    }
    CHECK_EQ_INT(n, 4);
    CHECK(m80_reg_channel(2) == &files_real);          /* the normal registration replaced the stub */
    CHECK(m80_reg_channel(2)->handler == h_b);
    CHECK(m80_reg_channel(3) == &plugins_stub);        /* a lone default stays active */
    CHECK(m80_reg_channel(4) == NULL);
    char names[128];
    CHECK_EQ_INT(m80_reg_channel_names(names, sizeof names), strlen("control, system, files, plugins (stub)"));
    CHECK_STR(names, "control, system, files, plugins (stub)");
    CHECK_EQ_INT(m80_reg_conflicts(NULL, NULL), 0);    /* an override is not a conflict */
}

static void test_reg_override_independent_of_registration_order(void)
{
    static m80_reg_channel_t real, stub;
    real = chan("real", M80_REG_PRIO_NORMAL, 9, "real", h_b, NULL);
    stub = chan("a_stub", M80_REG_PRIO_DEFAULT, 9, "stub", h_a, NULL); /* sorts first by id, still loses */
    m80_reg_add_channel(&real);
    m80_reg_add_channel(&stub);
    CHECK(m80_reg_channel(9) == &real);
    CHECK(m80_reg_channels() == &real && m80_reg_channel_next(&real) == NULL);
}

static void test_reg_builtin_channels_keep_boot_log_and_caps(void)
{
    /* the built-in set as services registers it: the log line and HELLO caps stay exactly as they were */
    static m80_reg_channel_t c0, c1, c2, c3;
    c3 = chan("plugins_stub", M80_REG_PRIO_DEFAULT, 3, "plugins (stub)", h_a, NULL);
    c1 = chan("system", M80_REG_PRIO_NORMAL, 1, "system", h_a, "stats");
    c2 = chan("files_stub", M80_REG_PRIO_DEFAULT, 2, "files (stub)", h_a, NULL);
    c0 = chan("control", M80_REG_PRIO_NORMAL, 0, "control", h_a, NULL);
    m80_reg_add_channel(&c3);
    m80_reg_add_channel(&c1);
    m80_reg_add_channel(&c2);
    m80_reg_add_channel(&c0);
    char names[128];
    m80_reg_channel_names(names, sizeof names);
    CHECK_STR(names, "control, system, files (stub), plugins (stub)");
    const char *caps[M80_REG_MAX_CAPS];
    CHECK_EQ_INT(m80_reg_caps(caps, M80_REG_MAX_CAPS), 1);
    CHECK_STR(caps[0], "stats");
}

static void test_reg_caps_ascending_channel_and_bounded(void)
{
    static m80_reg_channel_t a, b, c, d, e;
    a = chan("a", M80_REG_PRIO_NORMAL, 7, "profiles", h_a, "profiles");
    b = chan("b", M80_REG_PRIO_NORMAL, 1, "system", h_a, "stats");
    c = chan("c", M80_REG_PRIO_NORMAL, 6, "power", h_a, "");                 /* empty = none */
    d = chan("d", M80_REG_PRIO_NORMAL, 2, "files", h_a, "files");
    e = chan("e", M80_REG_PRIO_DEFAULT, 7, "profiles stub", h_a, "stub");    /* shadowed: not advertised */
    m80_reg_add_channel(&a);
    m80_reg_add_channel(&b);
    m80_reg_add_channel(&c);
    m80_reg_add_channel(&d);
    m80_reg_add_channel(&e);
    const char *caps[M80_REG_MAX_CAPS];
    CHECK_EQ_INT(m80_reg_caps(caps, M80_REG_MAX_CAPS), 3);
    CHECK_STR(caps[0], "stats");
    CHECK_STR(caps[1], "files");
    CHECK_STR(caps[2], "profiles");
    CHECK_EQ_INT(m80_reg_caps(caps, 2), 2);
    CHECK_STR(caps[1], "files");
    char names[16];
    CHECK_EQ_INT(m80_reg_channel_names(names, sizeof names), sizeof names - 1); /* truncated, terminated */
    CHECK_STR(names, "system, files, ");
}

static void test_reg_attach_registers_active_handlers(void)
{
    static m80_reg_channel_t a, b, s;
    static int ctx;
    a = chan("a", M80_REG_PRIO_NORMAL, 5, "deck", h_b, NULL);
    a.ctx = &ctx;
    b = chan("b", M80_REG_PRIO_NORMAL, 255, "log", h_a, NULL);
    s = chan("s", M80_REG_PRIO_DEFAULT, 5, "deck stub", h_a, NULL);
    m80_reg_add_channel(&a);
    m80_reg_add_channel(&b);
    m80_reg_add_channel(&s);
    static m80_link_t link;
    m80_link_port_t port = { 0 };
    m80_link_init(&link, &port);
    CHECK_EQ_INT(m80_reg_attach(&link), 2);
    CHECK(link.handlers[5].fn == h_b && link.handlers[5].ctx == &ctx);
    CHECK(link.handlers[255].fn == h_a);
    CHECK(link.handlers[0].fn == NULL);
}

static int g_conflicts;
static char g_conflict_msg[160];
static void on_conflict(void *ctx, const char *msg)
{
    (*(int *)ctx)++;
    snprintf(g_conflict_msg, sizeof g_conflict_msg, "%s", msg);
}

static void test_reg_conflicts_reported(void)
{
    static m80_reg_channel_t a, b, d1, d2;
    a = chan("files_a", M80_REG_PRIO_NORMAL, 2, "files", h_a, NULL);
    b = chan("files_b", M80_REG_PRIO_NORMAL, 2, "files", h_b, NULL);
    d1 = chan("x_stub", M80_REG_PRIO_DEFAULT, 4, "x", h_a, NULL);
    d2 = chan("y_stub", M80_REG_PRIO_DEFAULT, 4, "y", h_a, NULL);
    m80_reg_add_channel(&b);
    m80_reg_add_channel(&a);
    m80_reg_add_channel(&d2);
    m80_reg_add_channel(&d1);
    CHECK(m80_reg_channel(2) == &a); /* deterministic: the lowest id wins a tie */
    CHECK(m80_reg_channel(4) == &d1);
    g_conflicts = 0;
    CHECK_EQ_INT(m80_reg_conflicts(on_conflict, &g_conflicts), 2);
    CHECK_EQ_INT(g_conflicts, 2);
    CHECK(strstr(g_conflict_msg, "channel 4") && strstr(g_conflict_msg, "y_stub is ignored"));

    static m80_reg_setting_t s1 = { .id = "one", .key = "dup" }, s2 = { .id = "two", .key = "dup" };
    m80_reg_add_setting(&s2);
    m80_reg_add_setting(&s1);
    CHECK(m80_reg_setting("dup") == &s1);
    CHECK_EQ_INT(m80_reg_conflicts(on_conflict, &g_conflicts), 3);
    CHECK(strstr(g_conflict_msg, "setting \"dup\"") && strstr(g_conflict_msg, "two is ignored"));
}

/* ------------------------------------------------------------------------------------------------ settings */

static uint64_t g_level = 42;

static int get_level(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_put_uint(&r->w, g_level);
    return 0;
}

static int set_level(void *ctx, const m80_msg_t *m, m80_cbor_item_t v, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    uint64_t x;
    if (!m80_cbor_get_uint(v, &x) || x > 100) {
        r->err_msg = "level must be 0..100";
        return M80_ERR_BAD_PAYLOAD;
    }
    g_level = x;
    return 0;
}

static int get_text_ctx(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)m;
    m80_cbor_put_text(&r->w, (const char *)ctx);
    return 0;
}

static int get_busy(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    (void)m;
    m80_cbor_put_uint(&r->w, 1); /* partial output is discarded with the ERR */
    r->err_msg = "try later";
    return M80_ERR_BUSY;
}

static m80_reg_setting_t k_level = { .id = "level", .key = "level", .get = get_level, .set = set_level };
static m80_reg_setting_t k_ro = { .id = "ro", .key = "dbg.ro", .get = get_text_ctx, .ctx = (void *)"read-only" };
static m80_reg_setting_t k_busy = { .id = "busy", .key = "busy", .get = get_busy };
static m80_reg_setting_t k_23 = { .id = "k23", .key = "abcdefghijklmnopqrstuvw", .get = get_text_ctx, .ctx = (void *)"23" };
static m80_reg_setting_t k_24 = { .id = "k24", .key = "abcdefghijklmnopqrstuvwx", .get = get_text_ctx, .ctx = (void *)"24" };

static void add_test_settings(void)
{
    m80_reg_add_setting(&k_24);
    m80_reg_add_setting(&k_ro);
    m80_reg_add_setting(&k_level);
    m80_reg_add_setting(&k_23);
    m80_reg_add_setting(&k_busy);
}

/* One control.GET/SET through the registry dispatch: body built by the caller, reply bytes in g_out. */
static uint8_t g_body[128], g_out[128];
static int g_out_len;
static m80_reply_t g_reply;
typedef int (*dispatch_fn)(const m80_msg_t *, m80_reply_t *);

static int call(dispatch_fn fn, m80_cbor_writer_t *bw)
{
    int n = m80_cbor_writer_finish(bw);
    m80_msg_t m = { 0 };
    m.kind = M80_KIND_REQ;
    if (n > 0) {
        m.payload = g_body;
        m.plen = (size_t)n;
        if (!m80_cbor_parse(g_body, (size_t)n, &m.body)) return -100;
    }
    m80_cbor_writer_init(&g_reply.w, g_out, sizeof g_out);
    g_reply.err_msg = NULL;
    int code = fn(&m, &g_reply);
    g_out_len = m80_cbor_writer_finish(&g_reply.w);
    return code;
}

static m80_cbor_writer_t *body(void)
{
    static m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, g_body, sizeof g_body);
    return &w;
}

static m80_cbor_writer_t *key_body(const char *key)
{
    m80_cbor_writer_t *w = body();
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "key", key);
    m80_cbor_map_end(w);
    return w;
}

static m80_cbor_writer_t *set_body_uint(const char *key, uint64_t v)
{
    m80_cbor_writer_t *w = body();
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "key", key);
    m80_cbor_kv_uint(w, "value", v);
    m80_cbor_map_end(w);
    return w;
}

static void test_reg_get_dispatch(void)
{
    add_test_settings();
    /* {"value": 42} */
    CHECK_EQ_INT(call(m80_reg_get, key_body("level")), 0);
    const uint8_t want42[] = { 0xA1, 0x65, 'v', 'a', 'l', 'u', 'e', 0x18, 42 };
    CHECK_MEM(g_out, g_out_len, want42, sizeof want42);
    CHECK_EQ_INT(call(m80_reg_get, key_body("dbg.ro")), 0);
    const uint8_t want_ro[] = { 0xA1, 0x65, 'v', 'a', 'l', 'u', 'e', 0x69, 'r', 'e', 'a', 'd', '-', 'o', 'n', 'l', 'y' };
    CHECK_MEM(g_out, g_out_len, want_ro, sizeof want_ro);
    /* unknown key -> ERR 4 "unknown key" */
    CHECK_EQ_INT(call(m80_reg_get, key_body("nope")), M80_ERR_NOT_FOUND);
    CHECK_STR(g_reply.err_msg, "unknown key");
    /* the getter's own error passes through */
    CHECK_EQ_INT(call(m80_reg_get, key_body("busy")), M80_ERR_BUSY);
    CHECK_STR(g_reply.err_msg, "try later");
    /* keys of 23 bytes fit the buffer; 24 bytes never match and are a bad payload (as before the registry) */
    CHECK_EQ_INT(call(m80_reg_get, key_body("abcdefghijklmnopqrstuvw")), 0);
    CHECK_EQ_INT(call(m80_reg_get, key_body("abcdefghijklmnopqrstuvwx")), M80_ERR_BAD_PAYLOAD);
    CHECK(g_reply.err_msg == NULL);
    /* malformed bodies: none, not a map, no key, key not text */
    CHECK_EQ_INT(call(m80_reg_get, body()), M80_ERR_BAD_PAYLOAD);
    m80_cbor_writer_t *w = body();
    m80_cbor_put_text(w, "level");
    CHECK_EQ_INT(call(m80_reg_get, w), M80_ERR_BAD_PAYLOAD);
    w = body();
    m80_cbor_map_begin(w);
    m80_cbor_kv_text(w, "k", "level");
    m80_cbor_map_end(w);
    CHECK_EQ_INT(call(m80_reg_get, w), M80_ERR_BAD_PAYLOAD);
    w = body();
    m80_cbor_map_begin(w);
    m80_cbor_kv_uint(w, "key", 1);
    m80_cbor_map_end(w);
    CHECK_EQ_INT(call(m80_reg_get, w), M80_ERR_BAD_PAYLOAD);
    CHECK(g_reply.err_msg == NULL);
}

static void test_reg_set_dispatch(void)
{
    add_test_settings();
    g_level = 42;
    CHECK_EQ_INT(call(m80_reg_set, set_body_uint("level", 7)), 0);
    const uint8_t empty_map[] = { 0xA0 };
    CHECK_MEM(g_out, g_out_len, empty_map, sizeof empty_map);
    CHECK_EQ_INT(g_level, 7);
    /* the setter's validation error, with its message, and nothing applied */
    CHECK_EQ_INT(call(m80_reg_set, set_body_uint("level", 101)), M80_ERR_BAD_PAYLOAD);
    CHECK_STR(g_reply.err_msg, "level must be 0..100");
    CHECK_EQ_INT(g_level, 7);
    /* get-only and unknown keys -> ERR 4 "unknown key" */
    CHECK_EQ_INT(call(m80_reg_set, set_body_uint("dbg.ro", 1)), M80_ERR_NOT_FOUND);
    CHECK_STR(g_reply.err_msg, "unknown key");
    CHECK_EQ_INT(call(m80_reg_set, set_body_uint("nope", 1)), M80_ERR_NOT_FOUND);
    CHECK_STR(g_reply.err_msg, "unknown key");
    /* a missing "value" is a bad payload even for an unknown key (checked first, as before) */
    CHECK_EQ_INT(call(m80_reg_set, key_body("nope")), M80_ERR_BAD_PAYLOAD);
    CHECK(g_reply.err_msg == NULL);
    CHECK_EQ_INT(call(m80_reg_set, key_body("level")), M80_ERR_BAD_PAYLOAD);
    CHECK_EQ_INT(call(m80_reg_set, set_body_uint("abcdefghijklmnopqrstuvwx", 1)), M80_ERR_BAD_PAYLOAD);
    CHECK_EQ_INT(call(m80_reg_set, body()), M80_ERR_BAD_PAYLOAD);
}

/* control-like handler over a real link: the ERR frame for an unknown key is exactly {"code": 4, "msg": ...} */
typedef struct { uint8_t buf[512]; size_t len; } sink_t;
static int sink_write(void *ctx, const uint8_t *d, size_t n)
{
    sink_t *s = (sink_t *)ctx;
    if (n > sizeof s->buf - s->len) return -1;
    memcpy(s->buf + s->len, d, n);
    s->len += n;
    return (int)n;
}
static m80_hdr_t g_rx_hdr;
static uint8_t g_rx_payload[256];
static size_t g_rx_len;
static int g_rx_frames;
static void on_rx_frame(void *ctx, const m80_hdr_t *h, const uint8_t *p, size_t n)
{
    (void)ctx;
    g_rx_hdr = *h;
    memcpy(g_rx_payload, p, n < sizeof g_rx_payload ? n : sizeof g_rx_payload);
    g_rx_len = n;
    g_rx_frames++;
}
static int ctl(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    return m->method == 6 ? m80_reg_set(m, r) : m80_reg_get(m, r);
}

static void test_reg_get_unknown_key_err_frame(void)
{
    add_test_settings();
    static sink_t sink;
    static m80_link_t link;
    static m80_deframer_t df;
    sink.len = 0;
    m80_link_port_t port = { .write = sink_write, .write_ctx = &sink };
    m80_link_init(&link, &port);
    m80_link_register(&link, 0, ctl, NULL);
    m80_cbor_writer_t *w = key_body("nope");
    int n = m80_cbor_writer_finish(w);
    static uint8_t frame[M80_MAX_WIRE];
    m80_hdr_t h = { 1, 0, M80_KIND_REQ, 77, 7 };
    int fl = m80_frame_encode(&h, g_body, (size_t)n, M80_MAX_FRAME, frame, sizeof frame);
    CHECK(fl > 0);
    m80_link_feed(&link, frame, (size_t)fl);
    g_rx_frames = 0;
    m80_deframer_init(&df, on_rx_frame, NULL);
    m80_deframer_feed(&df, sink.buf, sink.len);
    CHECK_EQ_INT(g_rx_frames, 1);
    CHECK_EQ_INT(g_rx_hdr.kind, M80_KIND_ERR);
    CHECK_EQ_INT(g_rx_hdr.seq, 77);
    CHECK_EQ_INT(g_rx_hdr.method, 7);
    uint8_t want[64];
    m80_cbor_writer_t ew;
    m80_cbor_writer_init(&ew, want, sizeof want);
    m80_cbor_map_begin(&ew);
    m80_cbor_kv_uint(&ew, "code", 4);
    m80_cbor_kv_text(&ew, "msg", "unknown key");
    m80_cbor_map_end(&ew);
    int wl = m80_cbor_writer_finish(&ew);
    CHECK_MEM(g_rx_payload, g_rx_len, want, wl);
}

/* ------------------------------------------------------------------------------------------------ hooks */

static char g_trace[256];
static void trace(const char *s) { strncat(g_trace, s, sizeof g_trace - strlen(g_trace) - 1); }
static m80_link_t *g_seen_link;
static uint32_t g_seen_now;
static void init_a(m80_link_t *l) { g_seen_link = l; trace("a "); }
static void init_b(m80_link_t *l) { (void)l; trace("b "); }
static void init_c(m80_link_t *l) { (void)l; trace("c "); }
static void tick_x(m80_link_t *l, uint32_t now) { (void)l; g_seen_now = now; trace("x "); }
static void tick_y(m80_link_t *l, uint32_t now) { (void)l; (void)now; trace("y "); }
static const void *g_seen_req;
static void hello_h(m80_link_t *l, const struct m80_hello_req *q) { (void)l; g_seen_req = q; trace("h "); }

static void test_reg_hooks_ordered_by_phase_order_id(void)
{
    static m80_reg_hook_t a = { .id = "a", .kind = M80_PHASE_LINK, .order = 200, .init = init_a };
    static m80_reg_hook_t b = { .id = "b", .kind = M80_PHASE_LINK, .order = 100, .init = init_b };
    static m80_reg_hook_t c = { .id = "c", .kind = M80_PHASE_UI, .order = 999, .init = init_c };
    static m80_reg_hook_t b2 = { .id = "b2", .kind = M80_PHASE_LINK, .order = 100, .init = init_c };
    m80_reg_add_hook(&a);
    m80_reg_add_hook(&b2);
    m80_reg_add_hook(&c);
    m80_reg_add_hook(&b);
    g_trace[0] = 0;
    m80_reg_run_init(M80_PHASE_SETTINGS, NULL);
    CHECK_STR(g_trace, "");
    m80_reg_run_init(M80_PHASE_UI, NULL);
    CHECK_STR(g_trace, "c ");
    CHECK(m80_reg_link() == NULL);
    g_trace[0] = 0;
    static m80_link_t link;
    m80_reg_run_init(M80_PHASE_LINK, &link);
    CHECK_STR(g_trace, "b c a "); /* order 100 (ids b, b2), then 200 */
    CHECK(g_seen_link == &link);
    CHECK(m80_reg_link() == &link);
    CHECK(m80_reg_hook("b2") == &b2);
    CHECK(m80_reg_hook("zz") == NULL);
}

static void test_reg_tick_rate_limited(void)
{
    static m80_reg_hook_t y = { .id = "y", .kind = M80_REG_HOOK_TICK, .order = 2, .tick = tick_y };
    static m80_reg_hook_t x = { .id = "x", .kind = M80_REG_HOOK_TICK, .order = 1, .tick = tick_x };
    static m80_reg_hook_t i = { .id = "i", .kind = M80_PHASE_LINK, .order = 0, .init = init_a };
    m80_reg_add_hook(&y);
    m80_reg_add_hook(&i);
    m80_reg_add_hook(&x);
    g_trace[0] = 0;
    m80_reg_tick(NULL, 5000);                /* first poll ticks at once */
    CHECK_STR(g_trace, "x y ");
    CHECK_EQ_INT(g_seen_now, 5000);
    m80_reg_tick(NULL, 5050);
    m80_reg_tick(NULL, 5099);
    CHECK_STR(g_trace, "x y ");
    m80_reg_tick(NULL, 5100);                /* M80_TICK_MS after the last tick */
    CHECK_STR(g_trace, "x y x y ");
    m80_reg_tick(NULL, 5450);                /* late (busy link task): one tick, not a burst */
    m80_reg_tick(NULL, 5500);
    CHECK_STR(g_trace, "x y x y x y ");
    CHECK_EQ_INT(g_seen_now, 5450);
    /* the millisecond clock wraps */
    m80_reg_tick(NULL, 0xFFFFFFF0u);
    g_trace[0] = 0;
    m80_reg_tick(NULL, 0x00000010u);        /* 32 ms later */
    CHECK_STR(g_trace, "");
    m80_reg_tick(NULL, 0x00000054u);        /* 100 ms later */
    CHECK_STR(g_trace, "x y ");
}

static void test_reg_hello_hooks(void)
{
    static m80_reg_hook_t h = { .id = "h", .kind = M80_REG_HOOK_HELLO, .order = 1, .hello = hello_h };
    static m80_reg_hook_t t = { .id = "t", .kind = M80_REG_HOOK_TICK, .order = 0, .tick = tick_x };
    m80_reg_add_hook(&t);
    m80_reg_add_hook(&h);
    g_trace[0] = 0;
    static int fake_req;
    m80_reg_run_hello(NULL, (const struct m80_hello_req *)(const void *)&fake_req);
    CHECK_STR(g_trace, "h ");
    CHECK(g_seen_req == &fake_req);
}

/* The macros themselves (constructor registration), on the real global registry. */
static int macro_handler(void *c, const m80_msg_t *m, m80_reply_t *r) { (void)c; (void)m; (void)r; return M80_ERR_BUSY; }
static void macro_init(m80_link_t *l) { (void)l; }
M80_CHANNEL_DEFAULT(test_reg_macro_chan, .chan = 254, .name = "test", .handler = macro_handler, .cap = "test-cap");
M80_SETTING(test_reg_macro_key, .key = "test.reg.macro", .get = get_text_ctx, .ctx = (void *)"macro");
M80_INIT(test_reg_macro_init, M80_PHASE_SETTINGS, 12345, macro_init);

static void test_reg_macros_register_before_main(void)
{
    const m80_reg_channel_t *c = m80_reg_channel(254);
    CHECK(c != NULL);
    CHECK_STR(c->id, "test_reg_macro_chan");
    CHECK_EQ_INT(c->prio, M80_REG_PRIO_DEFAULT);
    CHECK(c->handler == macro_handler);
    CHECK_STR(c->cap, "test-cap");
    const m80_reg_setting_t *s = m80_reg_setting("test.reg.macro");
    CHECK(s != NULL && s->get == get_text_ctx && s->set == NULL);
    CHECK_STR(s->id, "test_reg_macro_key");
    const m80_reg_hook_t *h = m80_reg_hook("test_reg_macro_init");
    CHECK(h != NULL && h->kind == M80_PHASE_SETTINGS && h->order == 12345 && h->init == macro_init);
    CHECK_EQ_INT(m80_reg_conflicts(NULL, NULL), 0); /* nothing linked into the host tests collides */
}

TT_SUITE(run_m80_reg_tests, 600)
{
    RUN_ISOLATED(test_reg_channels_sorted_and_defaults_overridden);
    RUN_ISOLATED(test_reg_override_independent_of_registration_order);
    RUN_ISOLATED(test_reg_builtin_channels_keep_boot_log_and_caps);
    RUN_ISOLATED(test_reg_caps_ascending_channel_and_bounded);
    RUN_ISOLATED(test_reg_attach_registers_active_handlers);
    RUN_ISOLATED(test_reg_conflicts_reported);
    RUN_ISOLATED(test_reg_get_dispatch);
    RUN_ISOLATED(test_reg_set_dispatch);
    RUN_ISOLATED(test_reg_get_unknown_key_err_frame);
    RUN_ISOLATED(test_reg_hooks_ordered_by_phase_order_id);
    RUN_ISOLATED(test_reg_tick_rate_limited);
    RUN_ISOLATED(test_reg_hello_hooks);
    RUN(test_reg_macros_register_before_main);
}
