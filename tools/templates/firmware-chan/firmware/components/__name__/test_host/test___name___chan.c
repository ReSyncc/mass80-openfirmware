/* Channel @chan@ of @name@ through the registry: attached under its number, stub behaviour. */
#include "tiny_test.h"
#include "m80_reg.h"

static int request(uint8_t kind, uint16_t method, m80_reply_t *r)
{
    static uint8_t buf[256];
    const m80_reg_channel_t *c = m80_reg_channel(@chan@);
    m80_msg_t m = { 0 };
    m.chan = @chan@;
    m.kind = kind;
    m.method = method;
    m80_cbor_writer_init(&r->w, buf, sizeof buf);
    r->err_msg = NULL;
    return c->handler(c->ctx, &m, r);
}

static void test_@name@_chan_registered(void)
{
    const m80_reg_channel_t *c = m80_reg_channel(@chan@);
    CHECK(c != NULL);
    CHECK_STR(c->name, "@name@");
    CHECK(c->cap == NULL); /* the scaffold advertises nothing: HELLO caps are unchanged */
}

static void test_@name@_chan_stub_rejects_every_method(void)
{
    m80_reply_t r;
    CHECK(m80_reg_channel(@chan@) != NULL);
    for (uint16_t method = 0; method < 64; method++) {
        CHECK_EQ_INT(request(M80_KIND_REQ, method, &r), M80_ERR_UNKNOWN_METHOD);
        CHECK(r.err_msg == NULL); /* the link then sends its default text, "unknown method" */
    }
    CHECK_EQ_INT(request(M80_KIND_EVT, 1, &r), 0);
}

TT_SUITE(run_@name@_chan_tests, 1000)
{
    RUN(test_@name@_chan_registered);
    RUN(test_@name@_chan_stub_rejects_every_method);
}
