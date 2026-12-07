/*
 * Start-up stages (design/screens/keyboard/boot.md "Stages", design/components/keyboard/boot-ring.md "Fill rule"): the
 * ordered steps whose completion the start-up screen's ring shows. A stage is registered by the component that does
 * the work, in the m80reg style (a static struct linked into a sorted list by a constructor before app_main; no heap;
 * link order never matters), and signalled while the work runs:
 *
 *   M80_BOOT_STAGE(wifi, .order = 450, .name = "JOINING THE NETWORK");    // stage id "wifi"
 *   ...
 *   boot_stage_start("wifi");   ...the slow work...   boot_stage_done("wifi");
 *
 * Start-up is one sequence on the main task, and so are the stages: starting a stage completes every stage before it
 * (by order), and the ring lights the completed prefix. A signal naming an unknown stage is ignored (and logged); a
 * stage nobody signals is completed when start-up ends (boot_finish(), main.c), so a registered stage can never hold
 * the start-up screen up. Pick `order` so that the stage sits where its work runs among the built-in stages, which
 * main.c and this component map onto the firmware's real start-up phases:
 *
 *   order  id        stage line when slow   real start-up work (firmware/main/main.c)
 *   100    display   STARTING THE SCREEN    NVS (settings_init: brightness, boot id), backlight PWM, panel, touch,
 *                                           LVGL; ends once the start-up screen is drawn and the backlight is on
 *   200    storage   READING THE CARD       the M-Panel contacts (log line), the SD card mount
 *   300    settings  LOADING SETTINGS       M80_PHASE_SETTINGS hooks before the boot activation
 *   400    profile   LOADING PROFILE        the boot activation (profile_boot, M80_PHASE_SETTINGS 900), signalled by
 *                                           the profile component itself (begun and done around it)
 *   500    screens   DRAWING THE SCREENS    the rest of M80_PHASE_SETTINGS (power_boot, 1000: in no stage until this
 *                                           one starts; the ring counts it here), ui_init + M80_PHASE_UI, then the
 *                                           link: transport, channels, M80_PHASE_LINK, the link task
 *
 * A name is the stage line shown when the stage is slow: upper case, in the type.mono-s glyph set, at most
 * BOOT_STAGE_NAME_MAX characters, so that "STILL STARTING: <name>" stays on one line within 448 px.
 *
 * Portable C (no ESP-IDF). The signals are implemented on the device by boot_esp.c (any task; they never block, except
 * that a test build may delay a stage's start on request, CONFIG_M80_BOOT_DEBUG); the state machine behind them is
 * boot_core.c, host-tested in test_host/.
 */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "m80_reg.h"

#ifdef __cplusplus
extern "C" {
#endif

#define BOOT_STAGE_NAME_MAX 30

/* The built-in stages' ids (design/screens/keyboard/boot.md). */
#define BOOT_STAGE_DISPLAY  "display"
#define BOOT_STAGE_STORAGE  "storage"
#define BOOT_STAGE_SETTINGS "settings"
#define BOOT_STAGE_PROFILE  "profile"
#define BOOT_STAGE_SCREENS  "screens"

typedef struct boot_stage {
    struct boot_stage *next;   /* registry use */
    const char *id;            /* set by the macro: the stage id */
    int order;                 /* place in the sequence: ascending, ties by id */
    const char *name;          /* the stage line when slow (see above) */
    /* run-time state, registry use */
    bool started, done;
    uint32_t started_ms, done_ms;
} boot_stage_t;

#define M80_BOOT_STAGE(id_, ...)                                                                                   \
    static boot_stage_t boot_stage_##id_;                                                                         \
    M80_REG_CTOR(boot_stage_##id_##_ctor) { boot_stage_register(&boot_stage_##id_); }                             \
    static boot_stage_t boot_stage_##id_ = { .id = #id_, __VA_ARGS__ }

void boot_stage_register(boot_stage_t *s);

/** Stage `id` has started (every stage before it is complete). False if no stage has that id. */
bool boot_stage_start(const char *id);
/** Stage `id` has completed (and every stage before it). False if no stage has that id. */
bool boot_stage_done(const char *id);
/** Start-up is over: every stage not completed yet is completed now (main.c, after the last phase). */
void boot_finish(void);

#ifdef __cplusplus
}
#endif
