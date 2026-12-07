/* Device path validation for channel 2 (files_core.h). Portable C; fuzzed by test_host/test_files_path.c.
 *
 * Accepted paths are exactly the ones FatFs (LFN, UTF-8 API) stores under the very name given: FatFs treats '\' as a
 * separator, rejects * : < > | " ? and DEL, ends a name at any control character and silently drops trailing dots
 * and spaces, so all of those are refused here instead of being mangled on the card. */
#include "files_core.h"
#include <string.h>

static bool fat_forbidden(uint8_t c) { return c == '\\' || c == '*' || c == ':' || c == '<' || c == '>' || c == '|' ||
                                              c == '"' || c == '?'; }

/* Decode one UTF-8 sequence at p[0..n) (n >= 1, p[0] >= 0x80). Returns its length (2..4) with *cp, or 0 if it is
 * malformed, truncated, overlong, a surrogate or above U+10FFFF (RFC 3629, table 3-7 of the Unicode standard). */
static size_t utf8_decode(const uint8_t *p, size_t n, uint32_t *cp)
{
    uint8_t c = p[0];
    size_t len;
    uint8_t lo = 0x80, hi = 0xBF; /* allowed range of the second byte */
    if (c >= 0xC2 && c <= 0xDF) { len = 2; *cp = c & 0x1F; }
    else if (c >= 0xE0 && c <= 0xEF) {
        len = 3; *cp = c & 0x0F;
        if (c == 0xE0) lo = 0xA0;          /* overlong */
        if (c == 0xED) hi = 0x9F;          /* UTF-16 surrogates */
    } else if (c >= 0xF0 && c <= 0xF4) {
        len = 4; *cp = c & 0x07;
        if (c == 0xF0) lo = 0x90;          /* overlong */
        if (c == 0xF4) hi = 0x8F;          /* > U+10FFFF */
    } else {
        return 0;                          /* continuation byte, C0/C1 (overlong), F5..FF */
    }
    if (n < len) return 0;
    if (p[1] < lo || p[1] > hi) return 0;
    *cp = (*cp << 6) | (p[1] & 0x3F);
    for (size_t i = 2; i < len; i++) {
        if (p[i] < 0x80 || p[i] > 0xBF) return 0;
        *cp = (*cp << 6) | (p[i] & 0x3F);
    }
    return len;
}

files_path_err_t files_path_check(const char *path, size_t n)
{
    const uint8_t *p = (const uint8_t *)path;
    if (n == 0 || p[0] != '/') return FILES_PATH_NOT_ABSOLUTE;
    if (n > FILES_PATH_MAX) return FILES_PATH_TOO_LONG;
    if (n == 1) return FILES_PATH_OK; /* the root */
    size_t s = 1;
    for (;;) {
        size_t e = s;
        while (e < n && p[e] != '/') e++;
        size_t len = e - s;
        if (len == 0) return FILES_PATH_BAD_COMPONENT;                         /* "//" or a trailing '/' */
        if (len == 2 && p[s] == '.' && p[s + 1] == '.') return FILES_PATH_DOTDOT;
        if (len == 1 && p[s] == '.') return FILES_PATH_BAD_COMPONENT;
        size_t units = 0; /* UTF-16 code units: FatFs limits a name to 255 of them */
        for (size_t i = s; i < e;) {
            uint8_t c = p[i];
            if (c < 0x80) {
                if (c < 0x20 || c == 0x7F) return FILES_PATH_CONTROL;
                if (fat_forbidden(c)) return FILES_PATH_BAD_CHAR;
                i++;
                units++;
                continue;
            }
            uint32_t cp;
            size_t l = utf8_decode(p + i, e - i, &cp);
            if (!l) return FILES_PATH_BAD_UTF8;
            if (cp <= 0x9F) return FILES_PATH_CONTROL;                           /* C1 controls U+0080..U+009F */
            i += l;
            units += cp >= 0x10000 ? 2 : 1;
        }
        if (p[e - 1] == '.' || p[e - 1] == ' ') return FILES_PATH_TRAILING;
        if (units > 255) return FILES_PATH_TOO_LONG;
        if (e == n) return FILES_PATH_OK;
        s = e + 1;
    }
}

const char *files_path_strerror(files_path_err_t e)
{
    switch (e) {
    case FILES_PATH_OK: return "ok";
    case FILES_PATH_NOT_ABSOLUTE: return "path must start with '/'";
    case FILES_PATH_TOO_LONG: return "path longer than 255 bytes";
    case FILES_PATH_DOTDOT: return "path must not contain '..'";
    case FILES_PATH_BAD_COMPONENT: return "path contains an empty, '.', or invalid component";
    case FILES_PATH_CONTROL: return "path contains NUL or a control character";
    case FILES_PATH_BAD_CHAR: return "path contains a character FAT does not allow (\\ * : < > | \" ?)";
    case FILES_PATH_BAD_UTF8: return "path is not valid UTF-8";
    case FILES_PATH_TRAILING: return "path component ends with '.' or ' ' (FAT would drop it)";
    }
    return "invalid path";
}

/* Length of the staging directory's name if `name` starts with it (ASCII case-insensitive), else 0. */
static size_t staging_prefix(const char *name)
{
    const char *r = &FILES_STAGING[1];
    size_t i = 0;
    for (; r[i]; i++) {
        char a = name[i];
        if (a >= 'A' && a <= 'Z') a = (char)(a - 'A' + 'a');
        if (a != r[i]) return 0;
    }
    return i;
}

bool files_name_is_staging(const char *name)
{
    size_t n = staging_prefix(name);
    return n && name[n] == 0;
}

bool files_path_is_reserved(const char *p)
{
    if (p[0] != '/') return false;
    size_t n = staging_prefix(p + 1);
    return n && (p[1 + n] == 0 || p[1 + n] == '/');
}
