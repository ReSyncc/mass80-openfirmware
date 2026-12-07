/*
 * The USB connector in safe mode, layer (a) of docs/contracts/safemode "USB in safe mode": give the connector back to
 * the USB-Serial-JTAG (USJ, 303a:1001: the console, and the flashing tool's way into the ROM downloader) after a boot
 * that had handed it to USB_OTG11 / TinyUSB, so that the host really sees the USJ arrive.
 *
 * Why this is needed (found on the unit on the first flash; register by register in the contract):
 *   - esp_restart() on the ESP32-P4 is a CPU reset (LP_AON_CLKRST.HPCPU_RESET_CTRL0 hpcore0/1_sw_reset; reset cause
 *     SW_CPU_RESET 0x0C). It resets neither LP_SYS.USB_CTRL (the FSLS PHY mux, LP domain) nor the USB_OTG11 core, its
 *     USB_WRAP pad logic or their clocks (HP_SYS_CLKRST is only reset by a chip reset; IDF's start-up gates the
 *     OTG11 clocks only after a power-on or a core reset, esp_perip_clk_init()), nor the USJ: TinyUSB's core keeps
 *     its D+ pull-up and its address through the restart.
 *   - The previous hand-back (flash-1: mux back + USJ pad on, three register writes) moved the pull-up from the OTG
 *     core to the USJ without the line ever going low, so the host saw no disconnect: it kept talking to the old CDC
 *     device's address, the USJ (unaddressed) never answered and was never enumerated. On the unit: no 303a:1001 in
 *     safe mode after `reboot --mode safe`, no console after a plain `reboot`.
 *
 * The hand-back here is the vendor 0.13.4 "Enter Flash Mode" sequence, the one that works on this board (re/FINDINGS.md
 * 10.2 (e); register writes read from its tinyusb_driver_uninstall / dcd_disconnect / usb_del_phy and its
 * startMode=jtag boot), with a deliberate disconnect in between:
 *   release   USB_OTG11 (only if its bus clock is on: a gated core keeps no state worth touching):
 *               DWC2 GAHBCFG       GlblIntrMsk = 0                      (its interrupt off, TinyUSB dcd_int_disable)
 *               USB_WRAP.OTG_CONF  pad_pull_override=1, dp_pullup=0, dp_pulldown=1, dm_pullup=0, dm_pulldown=1
 *               DWC2 DCTL          |= SftDiscon                         (TinyUSB dcd_disconnect)
 *               1 ms, so an AHB burst the old boot left running can finish
 *               USB_WRAP.OTG_CONF  pad_pull_override=0                  (usb_del_phy)
 *               HP_SYS_CLKRST.SOC_CLK_CTRL1.usb_otg11_sys_clk_en = 0, LP_AON_CLKRST usb_otg11_48m_clk_en = 0
 *             USJ CONF0.usb_pad_enable = 0, LP_SYS.USB_CTRL sw_hw_usb_phy_sel=1 sw_usb_phy_sel=0 (USJ -> FSLS PHY 0,
 *             the connector; the vendor's jtag-mode value). Corrected with 0.1.2 (the unit, 0.1.1): the pad off does
 *             NOT take the USJ's D+ pull-up off -- it only stops it answering (the Flash mode button's 1 s pad-off
 *             was no disconnect). What the host sees leave is the link port: its SftDiscon leaves the line without a
 *             pull-up for the 1 ms before the mux hands it to the USJ (a hub sees 2.5 us of SE0); the USJ, pulled up
 *             but silent, then fails the host's first enumeration and a later retry finds it attached (host_ms 1688
 *             on a normal start). A boot that finds the USJ already on the connector (power-on state, or a safe mode
 *             before) is no disconnect at all: there layer (b) is what resets the USB.
 *   gap       SM_USB_GAP_MS with the USJ silent (below)
 *   attach    USJ bus clock and 48 MHz PHY clock on (as usb_serial_jtag_driver_install), its memory powered,
 *             LP_SYS.USB_CTRL again, INT_CLR bus-reset/SOF, CONF0 to its power-on configuration (no pull or pin
 *             override, internal PHY, pads on): the USJ pulls D+ up and the host sees a new device arrive.
 *   watch     USB_SERIAL_JTAG.INT_RAW.usb_bus_reset_int_raw: the host reset the USJ, i.e. it is enumerating it (an
 *             enabled hub port sends SOFs to whatever is on the line, so only a bus reset proves a new enumeration).
 *
 * The gap: USB 2.0 needs only 2.5 us of SE0 for a hub port to see a disconnect (TDDIS) and latches it, but a host
 * learns of it when it next polls the hub (a high-speed hub's status endpoint is typically read every 256 ms, the
 * keyboard's USB goes through such a hub next to its key-matrix controller) and then debounces the new connection for
 * at least 100 ms (TATTDB). 1000 ms covers a missed poll, the debounce and the host dropping the old device, with
 * margin; it costs nothing on a normal start (it runs while the finger window does) and one second on the way into
 * safe mode.
 *
 * Every access here is a register write or read of an always-clocked block (LP_SYS, LP_AON_CLKRST, HP_SYS_CLKRST, the
 * USJ, whose clock the hw profile keeps on), except the two OTG11 registers, which are touched only while that
 * core's bus clock is on. No waits other than the gap; nothing can hang.
 */
#include <inttypes.h>
#include "safemode_internal.h"
#include "esp_log.h"
#include "esp_private/periph_ctrl.h"
#include "esp_rom_sys.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "hal/usb_serial_jtag_ll.h"
#include "hal/usb_wrap_ll.h"
#include "soc/hp_sys_clkrst_struct.h"
#include "soc/lp_clkrst_struct.h"
#include "soc/lp_system_struct.h"
#include "soc/reg_base.h"
#include "soc/usb_serial_jtag_struct.h"
#include "soc/usb_wrap_struct.h"

static const char *TAG = "safemode";

#define OTG11_GAHBCFG    (DR_REG_USB11_BASE + 0x008)   /* DWC2 AHB configuration */
#define GAHBCFG_GLBLINTRMSK (1u << 0)
#define OTG11_DCTL       (DR_REG_USB11_BASE + 0x804)   /* DWC2 device control */
#define DCTL_SFTDISCON   (1u << 1)
#define USJ_INT_SOF      (1u << 1)
#define USJ_INT_BUS_RESET (1u << 9)

static sm_usb_info_t s_usb = { .host_ms = -1 };
static portMUX_TYPE s_usb_lock = portMUX_INITIALIZER_UNLOCKED;

static uint32_t now_ms(void) { return (uint32_t)(esp_timer_get_time() / 1000); }

static bool otg_routed_to_connector(uint32_t usb_ctrl) { return (usb_ctrl & 3u) == 3u; }
static bool otg_clocked(void) { return HP_SYS_CLKRST.soc_clk_ctrl1.reg_usb_otg11_sys_clk_en; }

/* The connector free of pull-ups: USB_OTG11 disconnected and stopped the way TinyUSB + usb_del_phy stop it, the USJ's
 * pads off, the mux on the USJ. */
static void release(void)
{
    if (otg_clocked()) {
        REG_CLR_BIT(OTG11_GAHBCFG, GAHBCFG_GLBLINTRMSK);      /* its interrupt off first (TinyUSB dcd_int_disable) */
        usb_wrap_otg_conf_reg_t c;
        c.val = USB_WRAP.otg_conf.val;
        c.pad_pull_override = 1;
        c.dp_pullup = 0;
        c.dp_pulldown = 1;
        c.dm_pullup = 0;
        c.dm_pulldown = 1;
        USB_WRAP.otg_conf.val = c.val;
        REG_SET_BIT(OTG11_DCTL, DCTL_SFTDISCON);
        esp_rom_delay_us(1000);
        USB_WRAP.otg_conf.pad_pull_override = 0;
        PERIPH_RCC_ATOMIC() {
            usb_wrap_ll_enable_bus_clock(false);
        }
    }
    usb_serial_jtag_ll_phy_enable_pad(false);
    LP_SYS.usb_ctrl.sw_hw_usb_phy_sel = 1;
    LP_SYS.usb_ctrl.sw_usb_phy_sel = 0;
}

void sm_usb_early(void)
{
    sm_usb_info_t *u = &s_usb;
    u->usb_ctrl = LP_SYS.usb_ctrl.val & 3u;
    u->usj_conf0 = USB_SERIAL_JTAG.conf0.val;
    u->otg_clock = otg_clocked();
    if (u->otg_clock) {
        u->otg_conf = USB_WRAP.otg_conf.val;
        u->otg_dctl = REG_READ(OTG11_DCTL);
    }
    const bool pad = (u->usj_conf0 & (1u << 14)) != 0;
    if (otg_routed_to_connector(u->usb_ctrl)) u->found = SM_USB_FOUND_LINK_PORT;
    else if (pad) u->found = u->otg_clock ? SM_USB_FOUND_HANDED_BACK : SM_USB_FOUND_POWER_ON;
    else u->found = u->otg_clock ? SM_USB_FOUND_USJ_OFF : SM_USB_FOUND_RELEASED;
    if (u->found == SM_USB_FOUND_POWER_ON) {
        u->attached = true;                                   /* nothing to do: the USJ is where power-on puts it */
        return;
    }
    release();
    u->released = true;
    u->acted = true;
    u->release_ms = now_ms();                                 /* a release by the previous boot (FOUND_RELEASED) adds
                                                               * its restart time to the gap; counted from here */
}

uint32_t sm_usb_gap_left_ms(void)
{
    if (!s_usb.released) return 0;
    const uint32_t e = now_ms() - s_usb.release_ms;
    return e >= SM_USB_GAP_MS ? 0 : SM_USB_GAP_MS - e;
}

void sm_usb_attach(void)
{
    sm_usb_info_t *u = &s_usb;
    if (!u->released) return;
    PERIPH_RCC_ATOMIC() {
        usb_serial_jtag_ll_enable_bus_clock(true);            /* APB clock and the 48 MHz clock of FSLS PHY 0 */
    }
    USB_SERIAL_JTAG.mem_conf.usb_mem_pd = 0;
    USB_SERIAL_JTAG.mem_conf.usb_mem_clk_en = 1;
    LP_SYS.usb_ctrl.sw_hw_usb_phy_sel = 1;
    LP_SYS.usb_ctrl.sw_usb_phy_sel = 0;
    USB_SERIAL_JTAG.int_clr.val = USJ_INT_BUS_RESET | USJ_INT_SOF;
    usb_serial_jtag_conf0_reg_t c;
    c.val = USB_SERIAL_JTAG.conf0.val;
    c.phy_sel = 0;                                            /* the internal PHY */
    c.exchg_pins_override = 0;
    c.exchg_pins = 0;
    c.vref_override = 0;
    c.pad_pull_override = 0;                                  /* the USJ controls its own pull-up */
    c.usb_pad_enable = 1;
    USB_SERIAL_JTAG.conf0.val = c.val;
    portENTER_CRITICAL(&s_usb_lock);
    u->attach_ms = now_ms();
    u->gap_ms = u->attach_ms - u->release_ms;
    u->released = false;
    u->attached = true;
    u->host_ms = -1;
    u->attaches++;
    portEXIT_CRITICAL(&s_usb_lock);
}

void sm_usb_attach_after_gap(void)
{
    if (!s_usb.released) return;
    for (uint32_t left; (left = sm_usb_gap_left_ms()) > 0;)
        vTaskDelay(pdMS_TO_TICKS(left < 10 ? 10 : left));
    sm_usb_attach();
}

void sm_usb_release(void)
{
    release();
    portENTER_CRITICAL(&s_usb_lock);
    s_usb.released = true;
    s_usb.attached = false;
    s_usb.release_ms = now_ms();
    portEXIT_CRITICAL(&s_usb_lock);
}

bool sm_usb_poll(void)
{
    sm_usb_info_t *u = &s_usb;
    if (!u->attached) return false;
    if (u->host_ms >= 0) return true;
    if (!(USB_SERIAL_JTAG.int_raw.val & USJ_INT_BUS_RESET)) return false;
    const bool ours = u->acted;                              /* else: enumerated since power-on, nothing to time */
    portENTER_CRITICAL(&s_usb_lock);
    u->host_ms = ours ? (int32_t)(now_ms() - u->attach_ms) : 0;
    portEXIT_CRITICAL(&s_usb_lock);
    if (ours)
        ESP_LOGI(TAG, "USB: a host reset the console %" PRId32 " ms after it was attached (enumerating 303a:1001)",
                 u->host_ms);
    return true;
}

sm_usb_info_t sm_usb_info(void)
{
    portENTER_CRITICAL(&s_usb_lock);
    const sm_usb_info_t u = s_usb;
    portEXIT_CRITICAL(&s_usb_lock);
    return u;
}

const char *sm_usb_found_id(sm_usb_found_t f)
{
    switch (f) {
    case SM_USB_FOUND_POWER_ON: return "power_on";
    case SM_USB_FOUND_LINK_PORT: return "link_port";
    case SM_USB_FOUND_HANDED_BACK: return "handed_back";
    case SM_USB_FOUND_RELEASED: return "released";
    case SM_USB_FOUND_USJ_OFF: return "usj_off";
    }
    return "?";
}
