/*
 * Built-in device-side services for the M80 Link channels (docs/PROTOCOL.md). Every channel handler and control
 * GET/SET key is self-registered through m80_reg.h (m80reg component) -- here and by any feature component:
 *   control (0)  svc_control.c: HELLO, PING, TIME_SET, INFO, REBOOT, SET, GET (OPEN/CLOSE -> unsupported for now);
 *                HELLO/INFO carry boot_id and build; HELLO's optional host_id/host_name are kept (GET link.host_id/name);
 *                HELLO caps come from the registered channels, SET/GET dispatch to the registered keys, and
 *                every accepted HELLO runs the M80_ON_HELLO hooks
 *   system  (1)  services.c: STATS -> appstate (the UI picks it up); advertises "stats"
 *   files   (2), plugins (3): services.c registers DEFAULT stubs that answer every request with ERR 8; a feature
 *                component replaces one by registering an M80_CHANNEL for that channel
 *   log   (255)  logfwd.c (logfwd.h): device log lines as LINE events while a host is linked (no handler: host->device
 *                traffic on 255 is not defined)
 * GET/SET keys registered here: brightness (settings.c); fw_ver, pogo, link.host_id, link.host_name,
 * dbg.backlight, dbg.link, dbg.time (svc_control.c); dbg.stats (services.c); dbg.log (logfwd.c). The ui component
 * adds dbg.screen, dbg.ui and dbg.clock.
 */
#pragma once
#include <stdint.h>
#include "esp_err.h"
#include "m80_link.h"

#ifdef __cplusplus
extern "C" {
#endif

#define M80FW_NAME "m80fw"

/** Open NVS and load persisted settings into appstate (call before the UI/backlight come up). */
esp_err_t settings_init(void);
uint8_t settings_brightness(void);
esp_err_t settings_set_brightness(uint8_t pct);
/** This boot's id (HELLO response, INFO): changes on every restart. Valid after settings_init(). */
uint32_t settings_boot_id(void);
/** Persisted boot counter (1 = first boot with this NVS). */
uint32_t settings_boot_count(void);

/** The firmware version (the app descriptor's, PROJECT_VER: the same for every build). */
const char *services_fw_version(void);
/** Which image runs: "<first 16 hex digits of the ELF SHA-256 in the app descriptor>-<profile>", profile "emu", "hw"
 *  or "test" (control HELLO / INFO "build", the start-up line in main.c). */
const char *services_build(void);

/** Register every channel of the m80reg registry on the link (logging any registration conflict). */
void services_register(m80_link_t *link);

/** RX hook for m80_link_esp_create(): feeds link liveness into appstate. */
void services_on_rx(void *ctx, const m80_hdr_t *h);

/** Poll hook for m80_link_esp_set_poll_hook(): runs the registered M80_TICK hooks on the link task. */
void services_poll(void *ctx, m80_link_t *link);

#ifdef __cplusplus
}
#endif
