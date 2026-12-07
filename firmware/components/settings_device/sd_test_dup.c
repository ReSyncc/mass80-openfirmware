/*
 * Test builds only (CONFIG_M80_SD_TEST_ROWS): second registrations, which the registries report at boot
 * ("registry conflict: ...") and ignore -- a row id already taken (identical to sd_test_rows.c's, so the page is the
 * same whichever registration came first), a wire key already taken, and a key that is not a valid wire key.
 */
#include "sdkconfig.h"
#if CONFIG_M80_SD_TEST_ROWS
#include "sd_test_rows.h"

SD_ROW(tst_button, SD_TEST_BUTTON_FIELDS);
SD_KEY(tst_key_again, .key = "tst.key", .label = "Test", .encode = sd_test_encode, .outcome = sd_test_outcome);
SD_KEY(tst_bad_key, .key = "Tst Key", .label = "Bad", .encode = sd_test_encode, .outcome = sd_test_outcome);

#endif
