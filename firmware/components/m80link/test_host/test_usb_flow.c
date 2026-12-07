/*
 * USB CDC transport flow control (m80_usb_flow.h) against a simulated TinyUSB CDC-ACM function and USB host.
 *
 * The simulation follows tinyusb 0.19's cdc_device.c: the bulk OUT endpoint is armed only while the RX FIFO can take a
 * whole packet (after every received packet and on every tud_cdc_n_read()); an un-armed endpoint NAKs the host. The
 * IN side moves at most one 64-byte packet per transfer, chained from the completion callback. Time is simulated in
 * 1 ms steps that only advance inside the flow's waits (or explicitly, for a busy link task), so every run is exact.
 */
#include <stdlib.h>
#include "tiny_test.h"
#include "m80_link.h"
#include "m80_usb_flow.h"

#define EP 64
#define RING_MAX 8192

typedef struct { uint8_t mem[RING_MAX]; size_t cap, head, count; } ring_t;

static void ring_init(ring_t *r, size_t cap) { r->cap = cap; r->head = r->count = 0; }
static size_t ring_space(const ring_t *r) { return r->cap - r->count; }
static void ring_put(ring_t *r, const uint8_t *d, size_t n)
{
    for (size_t i = 0; i < n; i++) r->mem[(r->head + r->count + i) % r->cap] = d[i];
    r->count += n;
}
static size_t ring_get(ring_t *r, uint8_t *d, size_t n)
{
    if (n > r->count) n = r->count;
    for (size_t i = 0; i < n; i++) d[i] = r->mem[(r->head + i) % r->cap];
    r->head = (r->head + n) % r->cap;
    r->count -= n;
    return n;
}

typedef struct sim {
    uint32_t now;                  /* ms */
    bool ready;                    /* configured and not suspended (tud_ready) */
    bool dtr;
    int pkts_per_ms;               /* bulk OUT packets the host can send per ms */
    /* host -> device */
    const uint8_t *out;
    size_t out_len, out_pos;
    ring_t rx;
    bool out_armed;
    bool cb_rearm;                 /* false: TinyUSB's re-arm after a packet always loses the claim race */
    uint32_t out_naks, out_packets;
    /* device -> host */
    ring_t tx;
    uint8_t epin[EP];
    size_t epin_len;
    bool in_busy;
    bool host_reading;
    int host_pkts_per_ms;          /* IN packets the host takes per ms while reading */
    uint32_t progress;             /* completed IN transfers */
    /* binary semaphores */
    bool rx_evt, tx_evt;
    uint32_t overflow;             /* bytes that did not fit a FIFO, i.e. lost: must stay 0 */
    void (*hook)(struct sim *s);   /* runs at the start of every simulated ms */
} sim_t;

static sim_t g_sim;
static m80_usb_flow_t g_flow;
static m80_usb_port_t g_port;
static uint8_t g_host_rx[1 << 20];
static size_t g_host_rx_len;

static void prep_out(sim_t *s)
{
    if (s->ready && !s->out_armed && ring_space(&s->rx) >= EP) s->out_armed = true;
}

static void flush_in(sim_t *s)
{
    if (s->ready && !s->in_busy && s->tx.count) {
        s->epin_len = ring_get(&s->tx, s->epin, EP);
        s->in_busy = true;
    }
}

static void sim_step(sim_t *s)
{
    s->now++;
    if (s->hook) s->hook(s);
    if (!s->ready) return;                                     /* suspended: nothing moves on the bus */
    for (int i = 0; i < s->pkts_per_ms; i++) {
        if (s->out_pos < s->out_len) {
            if (!s->out_armed) {
                s->out_naks++;
            } else {
                size_t n = s->out_len - s->out_pos < EP ? s->out_len - s->out_pos : EP;
                if (ring_space(&s->rx) < n) s->overflow += (uint32_t)n;
                else ring_put(&s->rx, s->out + s->out_pos, n);
                s->out_pos += n;
                s->out_packets++;
                s->out_armed = false;
                s->rx_evt = true;                              /* tud_cdc_rx_cb */
                if (s->cb_rearm) prep_out(s);
            }
        }
    }
    for (int i = 0; i < s->host_pkts_per_ms && s->host_reading && s->in_busy; i++) {
        if (g_host_rx_len + s->epin_len > sizeof g_host_rx) { s->overflow += (uint32_t)s->epin_len; return; }
        memcpy(g_host_rx + g_host_rx_len, s->epin, s->epin_len);
        g_host_rx_len += s->epin_len;
        s->in_busy = false;
        s->progress++;
        s->tx_evt = true;                                      /* tud_cdc_tx_complete_cb */
        flush_in(s);                                           /* cdcd_xfer_cb chains the next packet */
    }
}

static void sim_run(sim_t *s, uint32_t ms) { while (ms--) sim_step(s); }

/* ---- the port, as transport_usb_cdc.c implements it on TinyUSB */
static size_t p_read(void *c, uint8_t *b, size_t cap)
{
    sim_t *s = (sim_t *)c;
    size_t n = ring_get(&s->rx, b, cap);
    prep_out(s);
    return n;
}
static void p_wait_rx(void *c, uint32_t ms)
{
    sim_t *s = (sim_t *)c;
    for (uint32_t i = 0; i < ms && !s->rx_evt; i++) sim_step(s);
    s->rx_evt = false;
}
static bool p_connected(void *c) { sim_t *s = (sim_t *)c; return s->ready && s->dtr; }
static size_t p_tx_space(void *c) { return ring_space(&((sim_t *)c)->tx); }
static void p_tx_queue(void *c, const uint8_t *d, size_t n)
{
    sim_t *s = (sim_t *)c;
    if (n > ring_space(&s->tx)) { s->overflow += (uint32_t)n; return; }
    ring_put(&s->tx, d, n);
    if (s->tx.count >= EP) flush_in(s);                        /* tud_cdc_n_write() flushes a full packet */
}
static void p_tx_kick(void *c) { flush_in((sim_t *)c); }
static uint32_t p_tx_progress(void *c) { return ((sim_t *)c)->progress; }
static void p_wait_tx(void *c, uint32_t ms)
{
    sim_t *s = (sim_t *)c;
    for (uint32_t i = 0; i < ms && !s->tx_evt; i++) sim_step(s);
    s->tx_evt = false;
}
static uint32_t p_now(void *c) { return ((sim_t *)c)->now; }

static void host_line(bool dtr)
{
    g_sim.dtr = dtr;
    m80_usb_flow_line_state(&g_flow, dtr);
    g_sim.rx_evt = g_sim.tx_evt = true;
}

/* A configured device, host port open (mount + DTR rising edge), host reading at full speed. */
static void setup(size_t rx_cap, size_t tx_cap, uint32_t tx_timeout_ms)
{
    memset(&g_sim, 0, sizeof g_sim);
    ring_init(&g_sim.rx, rx_cap);
    ring_init(&g_sim.tx, tx_cap);
    g_sim.ready = true;
    g_sim.pkts_per_ms = g_sim.host_pkts_per_ms = 19;          /* full-speed bulk, as emu/usbhost.py schedules it */
    g_sim.host_reading = g_sim.cb_rearm = true;
    g_host_rx_len = 0;
    m80_usb_port_t port = {
        .ctx = &g_sim, .read = p_read, .wait_rx = p_wait_rx, .connected = p_connected, .tx_space = p_tx_space,
        .tx_queue = p_tx_queue, .tx_kick = p_tx_kick, .tx_progress = p_tx_progress, .wait_tx = p_wait_tx,
        .now_ms = p_now, .tx_capacity = tx_cap,
    };
    g_port = port;
    m80_usb_flow_init(&g_flow, &g_port, tx_timeout_ms);
    m80_usb_flow_mounted(&g_flow);
    prep_out(&g_sim);                                          /* cdcd_open() arms OUT */
    host_line(true);
}

static int rd(uint8_t *buf, size_t cap, uint32_t timeout_ms) { return m80_usb_flow_read(&g_flow, buf, cap, timeout_ms); }
static int wr(const uint8_t *buf, size_t n) { return m80_usb_flow_write(&g_flow, buf, n); }

/* a wire frame (control PING REQ, seq) carrying a CBOR byte string of plen bytes derived from seq */
static size_t make_frame(uint8_t *out, size_t cap, uint8_t kind, uint16_t seq, size_t plen)
{
    static uint8_t data[2048], cbor[2100];
    for (size_t i = 0; i < plen; i++) data[i] = (uint8_t)(seq * 31u + i);
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, cbor, sizeof cbor);
    m80_cbor_put_bytes(&w, data, plen);
    int n = m80_cbor_writer_finish(&w);
    m80_hdr_t h = { M80_PROTO_VER, 0, kind, seq, 2 };
    int len = m80_frame_encode(&h, cbor, (size_t)n, M80_MAX_FRAME, out, cap);
    return len < 0 ? 0 : (size_t)len;
}

/* host-side deframing of everything the device sent */
typedef struct { int n; uint16_t seq[512]; size_t plen[512]; int bad_payload; } host_frames_t;
static host_frames_t g_hf;
static void host_on_frame(void *ctx, const m80_hdr_t *h, const uint8_t *p, size_t plen)
{
    host_frames_t *f = (host_frames_t *)ctx;
    uint8_t expect[M80_MAX_WIRE];
    m80_cbor_item_t it;
    const uint8_t *b = NULL;
    size_t bn = 0;
    if (!m80_cbor_parse(p, plen, &it) || !m80_cbor_get_bytes(it, &b, &bn)) { f->bad_payload++; return; }
    size_t len = make_frame(expect, sizeof expect, h->kind, h->seq, bn);   /* rebuild what this seq must carry */
    m80_hdr_t eh;
    const uint8_t *ep;
    size_t epl;
    static uint8_t dec[M80_MAX_FRAME];
    if (!len || m80_frame_decode(expect, len - 1, dec, sizeof dec, &eh, &ep, &epl) != M80_OK || epl != plen ||
        memcmp(ep, p, plen) != 0) f->bad_payload++;
    if (f->n < 512) { f->seq[f->n] = h->seq; f->plen[f->n] = bn; f->n++; }
}
static m80_deframer_t g_host_df;
static void host_deframe(void)
{
    memset(&g_hf, 0, sizeof g_hf);
    m80_deframer_init(&g_host_df, host_on_frame, &g_hf);
    m80_deframer_feed(&g_host_df, g_host_rx, g_host_rx_len);
}

/* ------------------------------------------------------------------------------------------------ RX */

static void test_usb_rx_burst_far_above_fifo_is_lossless(void)
{
    static uint8_t data[96 * 1024], got[96 * 1024];
    unsigned seed = 7, rs = 99;
    for (size_t i = 0; i < sizeof data; i++) data[i] = (uint8_t)tt_rand(&seed);
    setup(512, 1024, 500);
    g_sim.out = data;
    g_sim.out_len = sizeof data;                               /* 192x the RX FIFO, offered at bus speed */
    uint8_t buf[512];
    CHECK_EQ_INT(rd(buf, sizeof buf, 0), 1);                   /* session start: one delimiter, before any data */
    CHECK_EQ_INT(buf[0], 0);
    size_t got_len = 0;
    while (got_len < sizeof data && g_sim.now < 60000) {
        if (tt_rand(&rs) % 6 == 0) sim_run(&g_sim, tt_rand(&rs) % 40);   /* link task busy: host keeps pushing */
        size_t cap = 1 + tt_rand(&rs) % sizeof buf;
        int n = rd(buf, cap, 100);
        CHECK(n >= 0 && (size_t)n <= cap && got_len + (size_t)n <= sizeof got);
        memcpy(got + got_len, buf, (size_t)n);
        got_len += (size_t)n;
    }
    CHECK_EQ_INT(g_sim.overflow, 0);
    CHECK_MEM(got, got_len, data, sizeof data);
    CHECK(g_sim.out_naks > 1000);                              /* the full FIFO held the host off, many times */
    CHECK_EQ_INT(g_flow.stats.rx_bytes, sizeof data);
    CHECK_EQ_INT(g_flow.stats.rx_resyncs, 1);
}

static void test_usb_rx_read_rearms_without_waiting_for_a_packet(void)
{
    static uint8_t data[8192];
    memset(data, 0xA5, sizeof data);
    setup(512, 1024, 500);
    g_sim.out = data;
    g_sim.out_len = sizeof data;
    uint8_t buf[512];
    CHECK_EQ_INT(rd(buf, sizeof buf, 0), 1);
    sim_run(&g_sim, 20);                                       /* nobody reads: FIFO full, endpoint idle, NAKs */
    CHECK_EQ_INT(g_sim.rx.count, 512);
    CHECK(!g_sim.out_armed && g_sim.out_naks > 0);
    CHECK_EQ_INT(rd(buf, 32, 0), 32);                          /* less than a packet freed: stays idle */
    CHECK(!g_sim.out_armed);
    CHECK_EQ_INT(rd(buf, 100, 0), 100);                        /* now a packet fits: the read itself re-arms */
    CHECK(g_sim.out_armed);
    uint32_t pkts = g_sim.out_packets;
    sim_step(&g_sim);
    CHECK_EQ_INT(g_sim.out_packets, pkts + 2);                 /* the host is let through at once: 132 bytes free */

    /* TinyUSB's own re-arm after a packet lost to a concurrent claim, every time: reads alone keep RX going */
    setup(512, 1024, 500);
    g_sim.cb_rearm = false;
    g_sim.out = data;
    g_sim.out_len = sizeof data;
    CHECK_EQ_INT(rd(buf, sizeof buf, 0), 1);
    size_t total = 0;
    while (total < sizeof data && g_sim.now < 5000) {
        int n = rd(buf, sizeof buf, 100);
        CHECK(n >= 0);
        for (int i = 0; i < n; i++) CHECK_EQ_INT(buf[i], 0xA5);
        total += (size_t)n;
    }
    CHECK_EQ_INT(total, sizeof data);
    CHECK(g_sim.now <= sizeof data / EP + 2);                  /* one packet per ms at worst: never a stall */
    CHECK_EQ_INT(g_sim.overflow, 0);
}

static uint32_t g_hook_at;
static const uint8_t g_hello[] = "hello";
static void hook_host_sends_hello(sim_t *s)
{
    if (s->now == g_hook_at) { s->out = g_hello; s->out_len = 5; s->out_pos = 0; }
}

static void test_usb_rx_timeout_and_prompt_wakeup(void)
{
    setup(512, 1024, 500);
    uint8_t buf[64];
    CHECK_EQ_INT(rd(buf, sizeof buf, 0), 1);
    uint32_t t0 = g_sim.now;
    CHECK_EQ_INT(rd(buf, sizeof buf, 100), 0);                 /* nothing: returns after the timeout */
    CHECK_EQ_INT(g_sim.now - t0, 100);
    CHECK_EQ_INT(rd(buf, sizeof buf, 0), 0);                   /* zero timeout: no wait at all */
    CHECK_EQ_INT(g_sim.now - t0, 100);
    g_hook_at = g_sim.now + 30;
    g_sim.hook = hook_host_sends_hello;
    t0 = g_sim.now;
    CHECK_EQ_INT(rd(buf, sizeof buf, 100), 5);                 /* data arriving mid-wait ends the wait */
    CHECK_MEM(buf, 5, g_hello, 5);
    CHECK_EQ_INT(g_sim.now - t0, 30);
    g_sim.hook = NULL;
}

static void hook_resume(sim_t *s)
{
    if (s->now == g_hook_at) { s->ready = true; s->rx_evt = s->tx_evt = true; }   /* tud_resume_cb */
}

static void test_usb_rx_resumes_after_suspend_left_endpoint_idle(void)
{
    static uint8_t data[4096];
    memset(data, 0x3C, sizeof data);
    setup(512, 1024, 500);
    g_sim.out = data;
    g_sim.out_len = sizeof data;
    uint8_t buf[512];
    CHECK_EQ_INT(rd(buf, sizeof buf, 0), 1);
    sim_run(&g_sim, 20);                                       /* FIFO full, endpoint idle */
    g_sim.ready = false;                                       /* bus suspended */
    CHECK_EQ_INT(rd(buf, sizeof buf, 0), 512);                 /* the data is still there to read... */
    CHECK(!g_sim.out_armed);                                   /* ...but nothing can be armed while suspended */
    g_hook_at = g_sim.now + 5;
    g_sim.hook = hook_resume;
    uint32_t t0 = g_sim.now;
    int n = rd(buf, sizeof buf, 100);
    CHECK(n > 0);                                              /* re-armed on the resume event, data flows again */
    CHECK(g_sim.now - t0 <= 6);
    g_sim.hook = NULL;
    size_t total = 512 + (size_t)n;
    while (total < sizeof data && g_sim.now < 5000) total += (size_t)rd(buf, sizeof buf, 100);
    CHECK_EQ_INT(total, sizeof data);
    CHECK_EQ_INT(g_sim.overflow, 0);
}

/* ------------------------------------------------------------------------------------------------ sessions */

static void test_usb_sessions_resync_both_directions(void)
{
    setup(512, 1024, 500);
    CHECK_EQ_INT(g_flow.stats.sessions, 2);                    /* mount + DTR rising edge */
    uint8_t buf[64];
    static const uint8_t abc[] = { 'a', 'b', 'c' };
    CHECK_EQ_INT(rd(buf, sizeof buf, 0), 1);                   /* one delimiter for both */
    CHECK_EQ_INT(buf[0], 0);
    host_line(true);                                           /* RTS change, DTR still high: same session */
    g_sim.out = abc; g_sim.out_len = 3; g_sim.out_pos = 0;
    CHECK_EQ_INT(rd(buf, sizeof buf, 10), 3);
    CHECK_MEM(buf, 3, abc, 3);
    CHECK_EQ_INT(g_flow.stats.sessions, 2);
    host_line(false);
    host_line(true);                                           /* port closed and opened again */
    CHECK_EQ_INT(rd(buf, sizeof buf, 0), 1);
    CHECK_EQ_INT(buf[0], 0);
    CHECK_EQ_INT(rd(buf, sizeof buf, 0), 0);
    m80_usb_flow_mounted(&g_flow);                             /* bus reset + re-enumeration: DTR=1 counts again */
    host_line(true);
    CHECK_EQ_INT(g_flow.stats.sessions, 5);
    CHECK_EQ_INT(rd(buf, sizeof buf, 0), 1);
    CHECK_EQ_INT(rd(buf, sizeof buf, 0), 0);
    CHECK_EQ_INT(g_flow.stats.rx_resyncs, 3);

    /* TX: the first frame of a session goes out behind a delimiter, later ones do not */
    static uint8_t f[600];
    size_t fl = make_frame(f, sizeof f, M80_KIND_RSP, 1, 40);
    g_host_rx_len = 0;
    CHECK_EQ_INT(wr(f, fl), (int)fl);
    CHECK_EQ_INT(wr(f, fl), (int)fl);
    sim_run(&g_sim, 5);
    CHECK_EQ_INT(g_host_rx_len, 2 * fl + 1);
    CHECK_EQ_INT(g_host_rx[0], 0);
    CHECK_MEM(g_host_rx + 1, fl, f, fl);
    CHECK_MEM(g_host_rx + 1 + fl, fl, f, fl);
    host_line(false);
    CHECK_EQ_INT(wr(f, fl), (int)fl);                          /* closed: discarded whole, prefix still pending */
    CHECK_EQ_INT(g_flow.stats.tx_drop_closed, 1);
    host_line(true);
    g_host_rx_len = 0;
    CHECK_EQ_INT(wr(f, fl), (int)fl);
    sim_run(&g_sim, 5);
    CHECK_EQ_INT(g_host_rx_len, fl + 1);
    CHECK_EQ_INT(g_host_rx[0], 0);
    CHECK_EQ_INT(g_flow.stats.tx_frames, 3);
    CHECK_EQ_INT(g_sim.overflow, 0);
}

/* ------------------------------------------------------------------------------------------------ TX */

static void test_usb_tx_host_not_reading_drops_whole_frames_bounded(void)
{
    static uint8_t f[600];
    setup(512, 1024, 200);
    g_sim.host_reading = false;
    int queued = 0;
    uint16_t seq = 1;
    uint32_t t0 = g_sim.now;
    for (;; seq++) {                                           /* fill the FIFO: no waiting while it fits */
        size_t fl = make_frame(f, sizeof f, M80_KIND_RSP, seq, 280);
        if (g_port.tx_space(&g_sim) < fl + (seq == 1)) break;
        CHECK_EQ_INT(wr(f, fl), (int)fl);
        queued++;
    }
    CHECK(queued >= 3);
    CHECK_EQ_INT(g_sim.now, t0);
    size_t fl = make_frame(f, sizeof f, M80_KIND_RSP, seq, 280);
    CHECK_EQ_INT(wr(f, fl), -1);                               /* waits tx_timeout_ms, then dropped whole */
    CHECK_EQ_INT(g_sim.now - t0, 200);
    t0 = g_sim.now;
    seq++;
    fl = make_frame(f, sizeof f, M80_KIND_RSP, seq, 280);
    CHECK_EQ_INT(wr(f, fl), -1);                               /* still stalled: dropped without waiting */
    CHECK_EQ_INT(g_sim.now, t0);
    CHECK_EQ_INT(g_flow.stats.tx_drop_full, 2);
    CHECK_EQ_INT(g_flow.stats.tx_waits, 2);

    g_sim.host_reading = true;                                 /* host reads again */
    sim_run(&g_sim, 100);
    seq++;
    fl = make_frame(f, sizeof f, M80_KIND_RSP, seq, 280);
    CHECK_EQ_INT(wr(f, fl), (int)fl);                          /* progress seen: back to normal */
    sim_run(&g_sim, 50);
    host_deframe();
    CHECK_EQ_INT(g_host_df.dropped, 0);                        /* nothing torn */
    CHECK_EQ_INT(g_hf.bad_payload, 0);
    CHECK_EQ_INT(g_hf.n, queued + 1);
    for (int i = 0; i < queued; i++) CHECK_EQ_INT(g_hf.seq[i], i + 1);
    CHECK_EQ_INT(g_hf.seq[queued], seq);
    CHECK_EQ_INT(g_sim.overflow, 0);
}

static void test_usb_tx_slow_host_waits_instead_of_dropping(void)
{
    static uint8_t f[1200];
    setup(512, 1024, 200);
    g_sim.host_pkts_per_ms = 1;                                /* 64 bytes/ms */
    for (uint16_t seq = 1; seq <= 20; seq++) {
        size_t fl = make_frame(f, sizeof f, M80_KIND_RSP, seq, 900);
        uint32_t t0 = g_sim.now;
        CHECK_EQ_INT(wr(f, fl), (int)fl);
        CHECK(g_sim.now - t0 < 200);
    }
    sim_run(&g_sim, 100);
    host_deframe();
    CHECK_EQ_INT(g_flow.stats.tx_drop_full, 0);
    CHECK(g_flow.stats.tx_waits >= 18);
    CHECK_EQ_INT(g_host_df.dropped, 0);
    CHECK_EQ_INT(g_hf.n, 20);
    CHECK_EQ_INT(g_hf.bad_payload, 0);
}

static void hook_close_port(sim_t *s)
{
    if (s->now == g_hook_at) { s->dtr = false; m80_usb_flow_line_state(&g_flow, false); s->rx_evt = s->tx_evt = true; }
}

static void hook_suspend(sim_t *s)
{
    if (s->now == g_hook_at) { s->ready = false; s->rx_evt = s->tx_evt = true; }   /* tud_suspend_cb */
}

static void test_usb_tx_without_session_discards_and_never_blocks(void)
{
    static uint8_t f[1200];
    setup(512, 1024, 500);
    host_line(false);
    size_t fl = make_frame(f, sizeof f, M80_KIND_EVT, 1, 900);
    uint32_t t0 = g_sim.now;
    CHECK_EQ_INT(wr(f, fl), (int)fl);
    CHECK_EQ_INT(g_sim.now, t0);
    CHECK_EQ_INT(g_sim.tx.count, 0);
    CHECK_EQ_INT(g_flow.stats.tx_drop_closed, 1);

    host_line(true);
    g_sim.host_reading = false;
    CHECK_EQ_INT(wr(f, fl), (int)fl);                          /* fits */
    g_hook_at = g_sim.now + 50;
    g_sim.hook = hook_close_port;
    t0 = g_sim.now;
    CHECK_EQ_INT(wr(f, fl), (int)fl);                          /* waits... host closes the port at +50 */
    CHECK_EQ_INT(g_sim.now - t0, 50);
    CHECK_EQ_INT(g_flow.stats.tx_drop_closed, 2);
    CHECK_EQ_INT(g_flow.stats.tx_drop_full, 0);

    host_line(true);
    g_hook_at = g_sim.now + 20;
    g_sim.hook = hook_suspend;
    t0 = g_sim.now;
    CHECK_EQ_INT(wr(f, fl), (int)fl);                          /* bus suspended mid-wait: same */
    CHECK_EQ_INT(g_sim.now - t0, 20);
    CHECK_EQ_INT(g_flow.stats.tx_drop_closed, 3);
    g_sim.hook = NULL;
    CHECK_EQ_INT(g_sim.overflow, 0);
}

static void test_usb_tx_frame_larger_than_fifo_is_refused(void)
{
    static uint8_t f[300];
    setup(512, 256, 100);
    memset(f, 1, sizeof f);
    CHECK_EQ_INT(wr(f, 300), -1);
    CHECK_EQ_INT(wr(f, 256), -1);                              /* + the session delimiter does not fit either */
    CHECK_EQ_INT(g_flow.stats.tx_drop_oversize, 2);
    CHECK_EQ_INT(wr(f, 255), 255);
    CHECK_EQ_INT(wr(f, 256), 256);                             /* delimiter already sent */
    CHECK_EQ_INT(wr(f, 0), 0);
    CHECK_EQ_INT(g_sim.overflow, 0);
}

/* ------------------------------------------------------------------------------------------------ link on top */

static m80_link_t g_link;
static uint32_t g_handler_cost_ms;
static uint32_t link_now(void) { return g_sim.now; }
static int link_write(void *ctx, const uint8_t *d, size_t n) { (void)ctx; return m80_usb_flow_write(&g_flow, d, n); }
static int echo_handler(void *ctx, const m80_msg_t *m, m80_reply_t *r)
{
    (void)ctx;
    sim_run(&g_sim, g_handler_cost_ms);                        /* the link task is busy; the bus is not */
    if (m->plen) m80_cbor_put_raw(&r->w, m->payload, m->plen);
    return 0;
}

static void link_setup(void)
{
    m80_link_port_t port = { .write = link_write, .now_ms = link_now };
    m80_link_init(&g_link, &port);
    m80_link_register(&g_link, 0, echo_handler, NULL);
}

/* the link task's loop (link_esp.c) until every request was handled and the host has everything, or a time limit */
static void link_task_run(uint32_t requests, uint32_t limit_ms)
{
    uint8_t buf[512];
    while (g_sim.now < limit_ms) {
        int n = rd(buf, sizeof buf, 100);
        if (n > 0) m80_link_feed(&g_link, buf, (size_t)n);
        m80_link_poll(&g_link);
        if (g_link.stats.rx_frames >= requests && g_sim.out_pos == g_sim.out_len && !g_sim.tx.count && !g_sim.in_busy)
            break;
    }
}

static uint8_t g_req[512 * 1024];
static size_t make_requests(int count, unsigned seed)
{
    size_t len = 0;
    for (int i = 0; i < count; i++) {
        size_t plen = tt_rand(&seed) % 1500;
        len += make_frame(g_req + len, sizeof g_req - len, M80_KIND_REQ, (uint16_t)(i + 1), plen);
    }
    return len;
}

static uint32_t g_pause_at, g_pause_ms;
static void hook_host_pauses_reading(sim_t *s)
{
    if (s->now == g_pause_at) s->host_reading = false;
    if (s->now == g_pause_at + g_pause_ms) { s->host_reading = true; }
}

static void test_usb_link_interleaved_burst_lossless_when_host_reads(void)
{
    enum { N = 300 };
    setup(2048, 8192, 500);                                    /* the hw profile's FIFOs */
    link_setup();
    g_handler_cost_ms = 1;
    g_sim.out = g_req;
    g_sim.out_len = make_requests(N, 11);                      /* ~230 KB in one write, both directions busy */
    CHECK(g_sim.out_len > 200 * 1024);
    link_task_run(N, 120000);
    host_deframe();
    CHECK_EQ_INT(g_link.stats.rx_frames, N);
    CHECK_EQ_INT(g_link.stats.rx_dropped, 0);
    CHECK_EQ_INT(g_link.stats.tx_errors, 0);
    CHECK_EQ_INT(g_hf.n, N);
    CHECK_EQ_INT(g_hf.bad_payload, 0);
    CHECK_EQ_INT(g_host_df.dropped, 0);
    for (int i = 0; i < N; i++) CHECK_EQ_INT(g_hf.seq[i], i + 1);
    CHECK(g_sim.out_naks > 0);                                 /* RX flow control engaged */
    CHECK_EQ_INT(g_sim.overflow, 0);
}

static void test_usb_link_host_stall_costs_one_timeout_not_a_deadlock(void)
{
    enum { N = 300 };
    setup(2048, 8192, 500);
    link_setup();
    g_handler_cost_ms = 1;
    g_sim.out = g_req;
    g_sim.out_len = make_requests(N, 23);
    g_pause_at = 40;
    g_pause_ms = 3000;                                         /* host keeps writing but stops reading for 3 s */
    g_sim.hook = hook_host_pauses_reading;
    link_task_run(N, 120000);
    g_sim.hook = NULL;
    sim_run(&g_sim, 100);
    host_deframe();
    CHECK_EQ_INT(g_link.stats.rx_frames, N);                   /* every request reached the link: RX lossless */
    CHECK_EQ_INT(g_link.stats.rx_dropped, 0);
    CHECK(g_link.stats.tx_errors > 0);                         /* some replies had to go... */
    CHECK_EQ_INT(g_flow.stats.tx_drop_full, g_link.stats.tx_errors);   /* ...each one counted, whole */
    CHECK_EQ_INT(g_hf.n + (int)g_link.stats.tx_errors, N);     /* every request: one intact reply or one drop */
    CHECK_EQ_INT(g_hf.bad_payload, 0);
    CHECK_EQ_INT(g_host_df.dropped, 0);
    for (int i = 1; i < g_hf.n; i++) CHECK(g_hf.seq[i] > g_hf.seq[i - 1]);
    /* while stalled the link task kept draining RX: the whole run took about the pause plus the work, not a
       timeout per dropped reply */
    CHECK(g_sim.now < g_pause_at + g_pause_ms + N * g_handler_cost_ms + 2000);
    CHECK_EQ_INT(g_sim.overflow, 0);
}

static void test_usb_link_survives_bus_reset_mid_frame(void)
{
    static uint8_t f[2000], ping[600];
    setup(2048, 8192, 500);
    link_setup();
    g_handler_cost_ms = 0;
    size_t fl = make_frame(f, sizeof f, M80_KIND_REQ, 1, 1500);
    g_sim.out = f;
    g_sim.out_len = fl / 2;                                    /* half a request, then the bus resets */
    link_task_run(1, g_sim.now + 50);
    CHECK_EQ_INT(g_link.stats.rx_frames, 0);
    CHECK(g_link.rx.len > 0);                                  /* the link holds a partial frame */
    /* device side of the reset: cdcd_reset clears both FIFOs (an IN transfer in flight is lost), SET_CONFIGURATION
       re-opens the endpoints, the host opens the port again */
    ring_init(&g_sim.rx, 2048);
    ring_init(&g_sim.tx, 8192);
    g_sim.in_busy = g_sim.out_armed = false;
    m80_usb_flow_mounted(&g_flow);
    prep_out(&g_sim);
    host_line(true);
    size_t pl = make_frame(ping, sizeof ping, M80_KIND_REQ, 2, 100);
    g_sim.out = ping;
    g_sim.out_len = pl;
    g_sim.out_pos = 0;
    g_host_rx_len = 0;
    g_host_rx[g_host_rx_len++] = 0x42;                         /* host deframer also holds junk from before */
    link_task_run(1, g_sim.now + 500);
    sim_run(&g_sim, 10);
    host_deframe();
    CHECK_EQ_INT(g_link.stats.rx_frames, 1);                   /* the new session's request was not swallowed */
    CHECK_EQ_INT(g_link.stats.rx_dropped, 1);                  /* the torn one was dropped */
    CHECK_EQ_INT(g_hf.n, 1);
    CHECK_EQ_INT(g_hf.seq[0], 2);
    CHECK_EQ_INT(g_host_df.dropped, 1);                        /* host: the junk byte, then a clean reply */
}

TT_SUITE(run_usb_flow_tests, 310)
{
    RUN(test_usb_rx_burst_far_above_fifo_is_lossless);
    RUN(test_usb_rx_read_rearms_without_waiting_for_a_packet);
    RUN(test_usb_rx_timeout_and_prompt_wakeup);
    RUN(test_usb_rx_resumes_after_suspend_left_endpoint_idle);
    RUN(test_usb_sessions_resync_both_directions);
    RUN(test_usb_tx_host_not_reading_drops_whole_frames_bounded);
    RUN(test_usb_tx_slow_host_waits_instead_of_dropping);
    RUN(test_usb_tx_without_session_discards_and_never_blocks);
    RUN(test_usb_tx_frame_larger_than_fifo_is_refused);
    RUN(test_usb_link_interleaved_burst_lossless_when_host_reads);
    RUN(test_usb_link_host_stall_costs_one_timeout_not_a_deadlock);
    RUN(test_usb_link_survives_bus_reset_mid_frame);
}
