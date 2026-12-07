/* Shared setup of the profile host tests (profile_testkit.h). */
#include "profile_testkit.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static kit_t g_kit;

static bool kit_clock_valid(void *ctx) { return ((kit_t *)ctx)->clock_valid; }
static uint64_t kit_now(void *ctx) { return ((kit_t *)ctx)->now; }

static void kit_evt(void *ctx, uint16_t method, const uint8_t *p, size_t n)
{
    kit_t *k = ctx;
    if (k->use_link && k->link) {
        m80_link_send_evt(k->link, PROFILE_CHAN, method, p, n);
        return;
    }
    if (method != PROFILE_ACTIVE || k->nevt >= KIT_EVTS || n > sizeof k->evt[0].p) {
        k->nevt = KIT_EVTS + 1; /* flags misuse: tests check nevt */
        return;
    }
    memcpy(k->evt[k->nevt].p, p, n);
    k->evt[k->nevt].n = n;
    k->nevt++;
}

static void new_core(kit_t *k, profile_section_t *const *sections)
{
    k->env = (profile_env_t){
        .ctx = k, .fs = &k->tfs.ops, .hash = &k->sha, .clock_valid = kit_clock_valid, .now_s = kit_now,
        .send_evt = kit_evt,
    };
    profile_core_init(&k->core, &k->env, sections);
}

kit_t *kit_start(profile_section_t *const *sections)
{
    kit_t *k = &g_kit;
    fakefs_free(&k->fake);
    memset(k, 0, sizeof *k);
    fakefs_init(&k->fake, KIT_CARD_BYTES, KIT_CLUSTER);
    testfs_init(&k->tfs, &k->fake.ops);
    k->sha = ref_sha256_ops(&k->sha_ctx);
    new_core(k, sections);
    return k;
}

void kit_reboot(kit_t *k)
{
    profile_section_t *const *sections = k->core.sections;
    testfs_revive(&k->tfs);
    new_core(k, sections);
    profile_core_boot(&k->core);
    profile_core_recover(&k->core);
}

void kit_stop(kit_t *k) { fakefs_free(&k->fake); }

void kit_sha(const void *d, size_t n, uint8_t out[32]) { ref_sha256(d, n, out); }

const char *kit_path(const uint8_t id[16], const char *suffix, const char *file)
{
    static char buf[4][160];
    static int i;
    char hx[33];
    profile_hex(id, hx);
    char *b = buf[i++ & 3];
    if (file && *file) snprintf(b, sizeof buf[0], "/hosts/%s%s/%s", hx, suffix, file);
    else snprintf(b, sizeof buf[0], "/hosts/%s%s", hx, suffix);
    return b;
}

static void put(kit_t *k, const char *path, const void *data, size_t n)
{
    if (fakefs_put(&k->fake, path, data, n) != FILES_OK) {
        fprintf(stderr, "kit: cannot write %s\n", path);
        abort();
    }
}

void kit_seed(kit_t *k, const uint8_t id[16], const uint8_t rev[8], const char *name, const kit_file_t *files, int n,
              uint64_t last_used)
{
    profile_manifest_t m;
    memset(&m, 0, sizeof m);
    memcpy(m.host_id, id, 16);
    memcpy(m.rev, rev, 8);
    snprintf(m.name, sizeof m.name, "%s", name);
    for (int i = 0; i < n; i++) {
        put(k, kit_path(id, "", files[i].path), files[i].data, files[i].len);
        /* sorted insertion, as the manifest keeps them */
        profile_file_t f;
        snprintf(f.path, sizeof f.path, "%s", files[i].path);
        kit_sha(files[i].data, files[i].len, f.sha256);
        int at = m.nfiles;
        while (at > 0 && strcmp(m.files[at - 1].path, f.path) > 0) at--;
        memmove(&m.files[at + 1], &m.files[at], (size_t)(m.nfiles - at) * sizeof f);
        m.files[at] = f;
        m.nfiles++;
    }
    uint8_t buf[PROFILE_MANIFEST_MAX];
    int len = profile_manifest_encode(&m, buf, sizeof buf);
    if (len < 0) abort();
    put(k, kit_path(id, "", PROFILE_MANIFEST_FILE), buf, (size_t)len);
    if (last_used) {
        m80_cbor_writer_t w;
        uint8_t b[16];
        m80_cbor_writer_init(&w, b, sizeof b);
        m80_cbor_put_uint(&w, last_used);
        put(k, kit_path(id, "", PROFILE_LAST_USED_FILE), b, (size_t)m80_cbor_writer_finish(&w));
    }
}

void kit_stage(kit_t *k, const uint8_t id[16], const char *path, const void *data, size_t n)
{
    char p[160];
    snprintf(p, sizeof p, "%s/%s", kit_path(id, "", PROFILE_STAGING_DIR), path);
    put(k, p, data, n);
}

bool kit_exists(kit_t *k, const char *path) { return fakefs_lookup(&k->fake, path) >= 0; }

bool kit_file_is(kit_t *k, const char *path, const void *data, size_t n)
{
    int i = fakefs_lookup(&k->fake, path);
    if (i < 0 || k->fake.n[i].dir || k->fake.n[i].size != n) return false;
    return n == 0 || memcmp(k->fake.n[i].data, data, n) == 0;
}

void kit_hello(kit_t *k, const uint8_t *host_id)
{
    profile_core_hello(&k->core, host_id != NULL, host_id);
    profile_core_tick(&k->core);
}

int kit_req_max(kit_t *k, uint16_t method, const uint8_t *payload, size_t n, size_t max_payload)
{
    m80_cbor_item_t body = { NULL, 0 };
    if (payload && n && !m80_cbor_parse(payload, n, &body)) abort();
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, k->out, sizeof k->out);
    k->msg = NULL;
    int code = profile_core_request(&k->core, method, body, max_payload, &w, &k->msg);
    int len = code == 0 ? m80_cbor_writer_finish(&w) : 0;
    k->out_n = len < 0 ? 0 : (size_t)len;
    if (code == 0 && len < 0) return -1;
    return code;
}

int kit_req(kit_t *k, uint16_t method, const uint8_t *payload, size_t n)
{
    return kit_req_max(k, method, payload, n, M80_MAX_PAYLOAD);
}

size_t kit_begin_payload(uint8_t *buf, size_t cap, const uint8_t rev[8], const char *name)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bytes(&w, "rev", rev, 8);
    m80_cbor_kv_text(&w, "name", name);
    m80_cbor_map_end(&w);
    return (size_t)m80_cbor_writer_finish(&w);
}

size_t kit_commit_payload(uint8_t *buf, size_t cap, const uint8_t rev[8], const kit_file_t *files, int n)
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bytes(&w, "rev", rev, 8);
    m80_cbor_put_text(&w, "manifest");
    m80_cbor_map_begin(&w);
    for (int i = 0; i < n; i++) {
        uint8_t h[32];
        kit_sha(files[i].data, files[i].len, h);
        m80_cbor_kv_bytes(&w, files[i].path, h, 32);
    }
    m80_cbor_map_end(&w);
    m80_cbor_map_end(&w);
    return (size_t)m80_cbor_writer_finish(&w);
}

size_t kit_forget_payload(uint8_t *buf, size_t cap, const uint8_t id[16])
{
    m80_cbor_writer_t w;
    m80_cbor_writer_init(&w, buf, cap);
    m80_cbor_map_begin(&w);
    m80_cbor_kv_bytes(&w, "host_id", id, 16);
    m80_cbor_map_end(&w);
    return (size_t)m80_cbor_writer_finish(&w);
}

int kit_sync(kit_t *k, const uint8_t rev[8], const char *name, const kit_file_t *files, int n)
{
    uint8_t p[1400];
    size_t len = kit_begin_payload(p, sizeof p, rev, name);
    int code = kit_req(k, PROFILE_BEGIN, p, len);
    if (code) return code;
    for (int i = 0; i < n; i++) kit_stage(k, k->core.host_id, files[i].path, files[i].data, files[i].len);
    len = kit_commit_payload(p, sizeof p, rev, files, n);
    return kit_req(k, PROFILE_COMMIT, p, len);
}

bool kit_last_active(kit_t *k, uint8_t host_id[16], bool *has_host, uint8_t rev[8], char *source, size_t sn)
{
    if (k->nevt <= 0 || k->nevt > KIT_EVTS) return false;
    m80_cbor_item_t it, v;
    if (!m80_cbor_parse(k->evt[k->nevt - 1].p, k->evt[k->nevt - 1].n, &it)) return false;
    const uint8_t *b;
    size_t bn;
    *has_host = false;
    if (!m80_cbor_map_get(it, "host_id", &v)) return false;
    if (m80_cbor_get_bytes(v, &b, &bn) && bn == 16) {
        memcpy(host_id, b, 16);
        *has_host = true;
    }
    if (!m80_cbor_map_get(it, "rev", &v)) return false;
    if (m80_cbor_get_bytes(v, &b, &bn) && bn == 8) memcpy(rev, b, 8);
    return m80_cbor_map_get(it, "source", &v) && m80_cbor_get_text_buf(v, source, sn);
}
