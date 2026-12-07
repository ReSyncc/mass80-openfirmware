/*
 * The further rows of the sound panel (docs/contracts/sound/README.md "Seams" S2, sound_panel.h): the registry keeps
 * the rows in (order, id) order -- registration order is link order and not stable, so it does not decide; a second
 * registration of a row id is a registry conflict (logged at boot) and ignored. When the panel opens, sound_ui.c shows
 * the first row in that order whose shown() is true (decision S18, SOUND_ROWS_MAX 1), at screen 32, 332, below a
 * hairline of its own. Includes lvgl.h (through sound_panel.h), so device only: not in test_host/host.mk.
 */
#include <string.h>
#include "esp_log.h"
#include "m80_reg.h"
#include "sound_panel.h"
#include "sound_ui.h"

static const char *TAG = "sound";

static sound_row_t *s_rows; /* (order, id) order */
static const char *s_conflict;
static int s_conflicts;

static bool before(const sound_row_t *a, const sound_row_t *b)
{
    return a->order != b->order ? a->order < b->order : strcmp(a->id, b->id) < 0;
}

void sound_row_register(sound_row_t *r)
{
    if (!r || !r->id) return;
    for (sound_row_t *x = s_rows; x; x = x->next)
        if (strcmp(x->id, r->id) == 0) {
            s_conflict = r->id;
            s_conflicts++;
            return;
        }
    sound_row_t **p = &s_rows;
    while (*p && before(*p, r)) p = &(*p)->next;
    r->next = *p;
    *p = r;
}

sound_row_t *sound_rows_head(void) { return s_rows; }

/* The registrations ran before app_main (constructors): report a conflict once logging works. */
static void sound_report_conflicts(m80_link_t *link)
{
    (void)link;
    if (s_conflicts)
        ESP_LOGE(TAG, "registry conflict: sound row %s registered twice (%d ignored)", s_conflict, s_conflicts);
}
M80_INIT(sound_report_conflicts, M80_PHASE_SETTINGS, 1000, sound_report_conflicts);
