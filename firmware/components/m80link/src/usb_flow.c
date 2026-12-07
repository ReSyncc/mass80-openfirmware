/* USB CDC transport flow control: see m80_usb_flow.h. Portable C99; also compiled by firmware/test/host. */
#include "m80_usb_flow.h"
#include <string.h>

void m80_usb_flow_init(m80_usb_flow_t *f, const m80_usb_port_t *port, uint32_t tx_timeout_ms)
{
    memset(f, 0, sizeof *f);
    f->port = port;
    f->tx_timeout_ms = tx_timeout_ms;
}

static void new_session(m80_usb_flow_t *f)
{
    f->stats.sessions++;
    f->session = f->session + 1;
}

void m80_usb_flow_line_state(m80_usb_flow_t *f, bool dtr)
{
    if (dtr && !f->dtr) new_session(f);
    f->dtr = dtr;
}

void m80_usb_flow_mounted(m80_usb_flow_t *f)
{
    /* A bus reset clears the CDC FIFOs, possibly in the middle of a frame; even a host that never sets DTR gets a
     * clean start. The first DTR=1 of the new configuration is a session start as well. */
    f->dtr = false;
    new_session(f);
}

int m80_usb_flow_read(m80_usb_flow_t *f, uint8_t *buf, size_t cap, uint32_t timeout_ms)
{
    const m80_usb_port_t *p = f->port;
    if (!cap) return 0;
    const uint32_t start = p->now_ms(p->ctx);
    for (;;) {
        const uint32_t s = f->session;
        if (s != f->rx_session) {           /* end whatever partial frame the link's deframer holds */
            f->rx_session = s;
            f->stats.rx_resyncs++;
            buf[0] = 0;
            return 1;
        }
        const size_t n = p->read(p->ctx, buf, cap);     /* also re-arms the OUT endpoint once a packet fits */
        if (n) {
            f->stats.rx_bytes += (uint32_t)n;
            return (int)n;
        }
        const uint32_t waited = p->now_ms(p->ctx) - start;
        if (waited >= timeout_ms) return 0;
        p->wait_rx(p->ctx, timeout_ms - waited);
    }
}

int m80_usb_flow_write(m80_usb_flow_t *f, const uint8_t *buf, size_t n)
{
    static const uint8_t delimiter = 0;
    const m80_usb_port_t *p = f->port;
    if (!n) return 0;
    const uint32_t s = f->session;
    const bool resync = s != f->tx_session;
    const size_t need = n + (resync ? 1u : 0u);
    if (need > p->tx_capacity) {
        f->stats.tx_drop_oversize++;
        return -1;
    }
    if (!p->connected(p->ctx)) {        /* nobody listening: drop instead of blocking */
        f->stats.tx_drop_closed++;
        return (int)n;
    }
    if (p->tx_space(p->ctx) < need) {
        f->stats.tx_waits++;
        const uint32_t start = p->now_ms(p->ctx);
        for (;;) {
            p->tx_kick(p->ctx);
            if (p->tx_space(p->ctx) >= need) break;
            if (!p->connected(p->ctx)) {
                f->stats.tx_drop_closed++;
                return (int)n;
            }
            const uint32_t progress = p->tx_progress(p->ctx);
            if (f->tx_stalled && progress != f->tx_stall_progress) f->tx_stalled = false;   /* host reads again */
            const uint32_t waited = p->now_ms(p->ctx) - start;
            if (f->tx_stalled || waited >= f->tx_timeout_ms) {
                f->tx_stalled = true;
                f->tx_stall_progress = progress;
                f->stats.tx_drop_full++;
                return -1;
            }
            p->wait_tx(p->ctx, f->tx_timeout_ms - waited);
        }
    }
    f->tx_stalled = false;
    f->tx_session = s;
    if (resync) p->tx_queue(p->ctx, &delimiter, 1);
    p->tx_queue(p->ctx, buf, n);
    p->tx_kick(p->ctx);
    f->stats.tx_frames++;
    f->stats.tx_bytes += (uint32_t)n;
    return (int)n;
}
