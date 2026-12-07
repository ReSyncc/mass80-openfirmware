/* The safe-mode screen's words (safemode_copy.c) against the copy rules of
 * design/components/keyboard/safe-mode-screen.md: the design's rows verbatim, a title and three lines for every
 * cause, Latin-1, one line each, never an instruction to enter safe mode or to remove the M-Panel. (That each line
 * fits 448 px at its type role is checked on the drawn screen: tests/test_m80fw_safemode_screen.py.) */
#include <ctype.h>
#include "tiny_test.h"
#include "safemode_copy.h"

static const sm_reason_t REASONS[] = {SM_REASON_BOOT_LOOP, SM_REASON_PANEL_REMOVED, SM_REASON_FINGER_HELD,
                                      SM_REASON_REQUESTED, SM_REASON_HOME_HOLD, SM_REASON_NONE, (sm_reason_t)99};

/* Valid UTF-8 whose code points are all Latin-1 (U+0020-007E, U+00A0-00FF): the glyph set of type.text-s/-m */
static bool latin1_line(const char *s)
{
    for (const unsigned char *p = (const unsigned char *)s; *p; p++) {
        if (*p >= 0x20 && *p <= 0x7E) continue;
        if ((*p == 0xC2 && p[1] >= 0xA0 && p[1] <= 0xBF) || (*p == 0xC3 && p[1] >= 0x80 && p[1] <= 0xBF)) {
            p++;
            continue;
        }
        return false; /* control characters (a newline: a wrap), other code points */
    }
    return true;
}

static bool contains_ci(const char *s, const char *needle)
{
    size_t n = strlen(needle);
    for (; *s; s++) {
        size_t i = 0;
        while (i < n && s[i] && tolower((unsigned char)s[i]) == tolower((unsigned char)needle[i])) i++;
        if (i == n) return true;
    }
    return false;
}

static void test_design_rows_verbatim(void)
{
    sm_copy_t c;
    sm_screen_copy(SM_REASON_BOOT_LOOP, 3, &c);
    CHECK_STR(c.title, "The last 3 starts did not finish");
    CHECK_STR(c.line[0], "The keyboard stopped trying, so it can still be repaired.");
    CHECK_STR(c.line[1], "Start normally tries once more.");
    CHECK_STR(c.line[2], "Flash mode gets the keyboard ready for the flashing tool.");
    sm_screen_copy(SM_REASON_PANEL_REMOVED, 0, &c);
    CHECK_STR(c.title, "M-Panel removed");
    CHECK_STR(c.line[0], "USB is in flashing mode: the flashing tool can connect.");
    CHECK_STR(c.line[1], "Start normally restarts once without these checks.");
    CHECK_STR(c.line[2], "Flash mode gets the keyboard ready for the flashing tool.");
    /* the count is the decision's */
    sm_screen_copy(SM_REASON_BOOT_LOOP, 7, &c);
    CHECK_STR(c.title, "The last 7 starts did not finish");
    sm_screen_copy(SM_REASON_BOOT_LOOP, 1, &c);
    CHECK_STR(c.title, "The last start did not finish");
}

static void test_every_cause_follows_the_rules(void)
{
    for (size_t ri = 0; ri < sizeof REASONS / sizeof REASONS[0]; ri++) {
        sm_copy_t c;
        memset(&c, 0x55, sizeof c);
        sm_screen_copy(REASONS[ri], 3, &c);
        size_t tn = strlen(c.title);
        CHECK(tn > 0 && tn <= 40);                               /* about 40 characters at type.text-m */
        CHECK(isupper((unsigned char)c.title[0]));               /* sentence case ... */
        CHECK(c.title[tn - 1] != '.');                           /* ... no full stop */
        CHECK(latin1_line(c.title));
        for (int k = 0; k < SM_COPY_LINES; k++) {
            CHECK(c.line[k] != NULL);
            size_t n = strlen(c.line[k]);
            CHECK(n > 0 && n <= 65);                             /* about 65 characters at type.text-s */
            CHECK(latin1_line(c.line[k]));
            CHECK(c.line[k][n - 1] == '.');
        }
        /* one idea per line, in order: the state, then what each button does, by its name */
        CHECK(strncmp(c.line[1], "Start normally ", 15) == 0);
        CHECK(strncmp(c.line[2], "Flash mode ", 11) == 0);
        /* never how to get here, never the M-Panel as a step */
        const char *all[] = {c.title, c.line[0], c.line[1], c.line[2]};
        for (int k = 0; k < 4; k++) {
            CHECK(!contains_ci(all[k], "hold"));
            CHECK(!contains_ci(all[k], "plug"));         /* (the flash-mode screen says how to leave it, not this one) */
            CHECK(!contains_ci(all[k], "remove the"));
            CHECK(!contains_ci(all[k], "take off"));
            CHECK(!contains_ci(all[k], "detach"));
            CHECK(!contains_ci(all[k], "attach"));
            CHECK(!contains_ci(all[k], "to enter"));
            CHECK(!contains_ci(all[k], "restart in safe mode"));
            if (REASONS[ri] != SM_REASON_PANEL_REMOVED) CHECK(!contains_ci(all[k], "M-Panel"));
        }
    }
}

static void test_causes_have_their_own_titles(void)
{
    sm_copy_t a, b;
    for (size_t i = 0; i < 5; i++)
        for (size_t j = 0; j < i; j++) {
            sm_screen_copy(REASONS[i], 3, &a);
            sm_screen_copy(REASONS[j], 3, &b);
            CHECK(strcmp(a.title, b.title) != 0);
        }
    sm_screen_copy((sm_reason_t)99, 3, &a);                      /* unknown: generic */
    CHECK_STR(a.title, "Started in safe mode");
    /* requested: one row (REBOOT "bootloader" and Enter flash mode show the flash-mode screen instead: no copy here) */
    sm_screen_copy(SM_REASON_REQUESTED, 0, &a);
    CHECK_STR(a.title, "Asked to start in safe mode");
    CHECK_STR(a.line[0], "USB is in flashing mode: the flashing tool can connect.");
    CHECK_STR(a.line[1], "Start normally restarts once without the start-up checks.");
    CHECK_STR(a.line[2], "Flash mode gets the keyboard ready for the flashing tool.");
    /* trigger 5: what was detected, and that Start normally does not loop on a finger left there */
    sm_screen_copy(SM_REASON_HOME_HOLD, 0, &a);
    CHECK_STR(a.title, "A finger was held on the home screen");
    CHECK_STR(a.line[1], "Start normally restarts; a finger left on the screen is ignored.");
}

/* The flash-mode screen: the design's copy verbatim, both forms, the same rules */
static void test_flash_screen_copy(void)
{
    sm_copy_t c;
    sm_flash_copy(true, &c);
    CHECK_STR(c.title, "Ready to install firmware");
    CHECK_STR(c.line[0], "USB is in flashing mode: the flashing tool can connect.");
    CHECK_STR(c.line[1], "Leave flash mode restarts the keyboard normally.");
    CHECK_STR(c.line[2], "Unplugging the keyboard and plugging it in does the same.");
    sm_flash_copy(false, &c);
    CHECK_STR(c.title, "Ready to install firmware");
    CHECK_STR(c.line[0], "USB is in flashing mode: the flashing tool can connect.");
    CHECK_STR(c.line[1], "The screen stays like this until the keyboard restarts.");
    CHECK_STR(c.line[2], "To leave, unplug the keyboard and plug it in again.");
    for (int b = 0; b < 2; b++) {
        sm_flash_copy(b, &c);
        CHECK(strlen(c.title) <= 40 && latin1_line(c.title));
        for (int k = 0; k < SM_COPY_LINES; k++) {
            CHECK(strlen(c.line[k]) <= 65 && latin1_line(c.line[k]) && c.line[k][strlen(c.line[k]) - 1] == '.');
            CHECK(!contains_ci(c.line[k], "M-Panel"));
        }
    }
}

/* The USB line: one muted line of at most ~65 characters, Latin-1, saying whether a host has the console and what the
 * boot did to put it on the bus */
static void test_usb_line(void)
{
    char buf[SM_USB_LINE_MAX];
    sm_usb_view_t v = { 0 };
    CHECK_STR(sm_usb_line(&v, buf, sizeof buf), "USB console: on the cable, no host yet");
    v.host = true;
    CHECK_STR(sm_usb_line(&v, buf, sizeof buf), "USB console: on the cable, host connected");
    v = (sm_usb_view_t){ .acted = true, .gap_ms = 1003 };
    CHECK_STR(sm_usb_line(&v, buf, sizeof buf), "USB console: back on the cable after 1.0 s off, no host yet");
    v.host = true;
    v.gap_ms = 2460;
    CHECK_STR(sm_usb_line(&v, buf, sizeof buf), "USB console: back on the cable after 2.5 s off, host connected");
    v = (sm_usb_view_t){ .acted = true, .full_reset = true, .host = true };
    CHECK_STR(sm_usb_line(&v, buf, sizeof buf), "USB console: on the cable after a full reset, host connected");
    /* the off time has at most four characters; one that rounds to 100.0 s or more reads ">99" (the design's rule) */
    v = (sm_usb_view_t){ .acted = true, .host = true, .gap_ms = 99949 };
    CHECK_STR(sm_usb_line(&v, buf, sizeof buf), "USB console: back on the cable after 99.9 s off, host connected");
    v.gap_ms = 99950;
    CHECK_STR(sm_usb_line(&v, buf, sizeof buf), "USB console: back on the cable after >99 s off, host connected");
    v.gap_ms = 254000;
    CHECK_STR(sm_usb_line(&v, buf, sizeof buf), "USB console: back on the cable after >99 s off, host connected");
    v = (sm_usb_view_t){ .acted = true, .gap_ms = UINT32_MAX };
    CHECK_STR(sm_usb_line(&v, buf, sizeof buf), "USB console: back on the cable after >99 s off, no host yet");
    const sm_usb_view_t all[] = {
        { 0 }, { .host = true }, { .acted = true, .gap_ms = 99999 }, { .acted = true, .host = true, .gap_ms = 99999 },
        { .full_reset = true }, { .full_reset = true, .host = true }, { .acted = true, .host = true, .gap_ms = 99949 },
        { .acted = true, .host = true, .gap_ms = UINT32_MAX },
    };
    for (size_t i = 0; i < sizeof all / sizeof all[0]; i++) {
        sm_usb_line(&all[i], buf, sizeof buf);
        CHECK(strlen(buf) <= 65 && latin1_line(buf));
        CHECK(strncmp(buf, "USB console: ", 13) == 0);
    }
    char small[8];
    CHECK_STR(sm_usb_line(&v, small, sizeof small), "USB con");                          /* truncates safely */
}

TT_SUITE(run_safemode_copy_tests, 1000)
{
    RUN(test_design_rows_verbatim);
    RUN(test_every_cause_follows_the_rules);
    RUN(test_causes_have_their_own_titles);
    RUN(test_usb_line);
    RUN(test_flash_screen_copy);
}
