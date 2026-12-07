/*
 * The reports seam as a consumer lane sees it in host_tests (written against the maintainer's stub; it holds for
 * the finished sd_keys.c): a key registered with SD_KEY from another file is kept, and with no platform installed
 * (host_tests never installs one outside test_sd_delivery.c) no computer is attached, so sd_changed() returns false
 * (the consumer's no-computer rule applies) and nothing is reported (encode / outcome never called). The delivery
 * itself: test_sd_delivery.c.
 */
#include "tiny_test.h"
#include "m80_reg.h"
#include "settings_device.h"
#include "../sd_internal.h"

static int g_encodes, g_outcomes;
static bool tst_encode(void *ctx, m80_cbor_writer_t *w)
{
    (void)ctx;
    g_encodes++;
    m80_cbor_put_text(w, "paper");
    return true;
}
static void tst_outcome(void *ctx, sd_outcome_t o, const char *reason)
{
    (void)ctx;
    (void)o;
    (void)reason;
    g_outcomes++;
}

/* A consumer's registration, exactly as theme-fw / power-fw2 write theirs (wire keys of their own: "tst.*"). */
SD_KEY(tst_sd_key, .key = "tst.key", .label = "Test", .encode = tst_encode, .outcome = tst_outcome);
SD_KEY(tst_sd_quiet, .key = "tst.quiet", .label = NULL, .encode = tst_encode, .outcome = tst_outcome);

static void test_sd_key_registration_is_kept(void)
{
    const sd_key_t *k = sd_key_find("tst.key");
    CHECK(k != NULL);
    CHECK_STR(k->id, "tst_sd_key");
    CHECK_STR(k->label, "Test");
    CHECK(k->encode == tst_encode && k->outcome == tst_outcome);
    k = sd_key_find("tst.quiet");
    CHECK(k != NULL);
    CHECK(k->label == NULL);
    CHECK(sd_key_find("tst.none") == NULL);
}

static void test_sd_stub_never_attached_so_nothing_is_reported(void)
{
    g_encodes = g_outcomes = 0;
    CHECK(!sd_attached());
    CHECK(!sd_changed("tst.key"));  /* false: the caller applies its no-computer rule */
    CHECK(!sd_pending("tst.key"));
    CHECK(!sd_changed("tst.unregistered"));
    CHECK(!sd_pending("tst.unregistered"));
    CHECK_EQ_INT(g_encodes, 0);
    CHECK_EQ_INT(g_outcomes, 0);
}

TT_SUITE(run_settings_device_stub_tests, 1000)
{
    RUN(test_sd_key_registration_is_kept);
    RUN(test_sd_stub_never_attached_so_nothing_is_reported);
}
