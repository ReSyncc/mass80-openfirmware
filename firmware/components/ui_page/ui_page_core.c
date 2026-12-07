/* ui_page core: the PAGE_SHOWN decision and payload (ui_page_core.h). Portable C. */
#include "ui_page_core.h"
#include <stdio.h>
#include <string.h>
#include "m80_cbor.h"

bool ui_page_step(ui_page_state_t *s, const char *page, bool linked)
{
    if (!page) page = "";
    if (strncmp(page, s->seen, sizeof s->seen) == 0) return false;
    snprintf(s->seen, sizeof s->seen, "%s", page);
    if (!linked || !page[0]) return false;
    s->sent++;
    return true;
}

int ui_page_payload(const char *page, uint8_t *buf, size_t cap)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_text(&w, "page", page ? page : "");
    m80_cbor_map_end(&w);
    return m80_cbor_writer_finish(&w);
}
