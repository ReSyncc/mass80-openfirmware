/*
 * Host unit tests of @name@: every test_*.c here is compiled with the sources host.mk names and every other
 * component's tests into one binary under ASan + UBSan.  make -C firmware/test/host test
 * (tiny_test.h: CHECK*, RUN, TT_SUITE; golden vectors: #include "vectors.h", golden_find("name")).
 */
#include "tiny_test.h"
#include "m80_reg.h"

/* The registrations ran before main(), as on the device before app_main(). */
static void test_@name@_start_hook_registered(void)
{
    const m80_reg_hook_t *h = m80_reg_hook("@name@_start");
    CHECK(h != NULL);
    CHECK_EQ_INT(h->kind, M80_PHASE_LINK);
    CHECK(h->init != NULL);
}

TT_SUITE(run_@name@_tests, 1000)
{
    RUN(test_@name@_start_hook_registered);
}
