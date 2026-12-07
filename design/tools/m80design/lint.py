"""Token-reference and font-size linter for the design docs and the reference screens.

Markdown (design/**/*.md): every inline code span that has the shape of a token reference must name a token that
exists. The shapes, always one per backtick span:
    color.<key>   any COLOR_KEYS entry, or an alias (color.hue-neutral, -fill, -edge, -on; color.on-error)
    hue, hue.fill, hue.edge, hue.on   the item's own hue
    radius.<name> keyboard radius or desktop-<n>  space.<n>    spacing step n x 4 px (space.4 = 16)
    type.<name>   keyboard type or desktop-<n>    motion.<name> keyboard motion or desktop-<n>
    size.<name>   a core metric or desktop-<n>    image.<name> the on-image set (incl. image.hue-<h>)
    fixed.<name>  a fixed colour                  weight.<name> a font weight (regular, medium, ...)
    shadow.<name> a shadow (shadow.desktop-float) desktop.<name> a desktop-only token (desktop.scrim)
Spans of any other shape (placeholders such as `color.<key>`, file names such as `type.md` or `desktop.css`, plain
words) are not references. Fenced code blocks are skipped.

CSS (design/reference/**/*.css): every var(--m80-*) must be a variable the generated tokens.css defines.

Keyboard reference files (design/reference/keyboard/**: .css, .js, .html): every font size must be a keyboard type
size in px or var(--m80-type-<keyboard type>-size). Checked: font-size and font declarations (in CSS, in <style>,
in style="" attributes and in JavaScript strings) and the JavaScript fontSize / font properties. A size computed at
run time (${...} in a template string, or an expression) cannot be checked and is reported.

design/SPEC.md and design/explorations/** are never linted. Findings read "path:line: message".
"""
import os
import re

from .emit import css_variables
from .resolve import COLOR_KEYS, color_aliases

_SPAN = re.compile(r'`([^`\n]+)`')
_REF = re.compile(r'(color|radius|space|type|weight|motion|size|image|fixed|shadow|desktop)\.([A-Za-z0-9_-]+)')
_HUE = re.compile(r'hue(?:\.([A-Za-z0-9_-]+))?')
_FENCE = re.compile(r'^\s{0,3}(```|~~~)')
_VAR = re.compile(r'var\(\s*(--m80-[A-Za-z0-9_-]+)\s*[,)]')
# A declaration starts a line or follows {, ;, whitespace or a string quote (so a selector such as .font:hover is
# not one); its value ends at ; } a quote < > or the end of the line.
_DECL = re.compile(r'(?:^|(?<=[{;\s"\'`]))(font-size|font)\s*:\s*([^;}"\'`<>\n]+)', re.M)
# JavaScript properties: a member assignment (el.style.fontSize = '20px', el.style.font = n + 'px') or an object key
# ({fontSize: '20px'}); a plain variable named font or fontSize is not a font size.
_JS_PROP = r'(?:(?<=\.)(fontSize|font)\s*=(?!=)|(?<![\w$.-])(fontSize|font)\s*:)\s*'
_JS_QUOTED = re.compile(_JS_PROP + r'([\'"`])(.*?)\3')
_JS_EXPR = re.compile(_JS_PROP + r'([^\'"`\s][^,;)}\n]*)')
_LENGTH = re.compile(r'(?<![\w.#-])(\d*\.?\d+)(px|em|rem|%|pt|vw|vh|vmin|vmax|ch|ex)(?![\w-])')
_TYPE_VAR = re.compile(r'var\(\s*--m80-type-([a-z0-9-]+)-size\s*\)')
_COMMENT = re.compile(r'/\*.*?\*/', re.S)
_HTML_COMMENT = re.compile(r'<!--.*?-->', re.S)
_LINE_COMMENT = re.compile(r'(?:^|(?<=\s))//[^\n]*', re.M)  # not after ':' so https://... survives
HUE_PARTS = ('fill', 'edge', 'on')
# `type.md`, `desktop.css`, `image.png` are file names, not token references (no token is named like an extension).
FILE_EXTENSIONS = frozenset(('md', 'css', 'js', 'mjs', 'ts', 'tsx', 'html', 'json', 'py', 'sh', 'png', 'svg', 'jpg',
                             'h', 'c', 'txt', 'cbor', 'csv', 'yaml', 'yml', 'toml', 'pdf', 'ttf', 'otf', 'woff2'))
KEYBOARD_SUFFIXES = ('.css', '.js', '.html')


def is_skipped(path):
    """True for design/SPEC.md and anything under design/explorations."""
    parts = os.path.normpath(path).split(os.sep)
    for i, p in enumerate(parts):
        if p == 'design':
            rest = parts[i + 1:]
            if rest == ['SPEC.md'] or (len(rest) > 1 and rest[0] == 'explorations'):
                return True
    return False


def _is_keyboard(path):
    """A keyboard reference file: .css, .js or .html under a reference/keyboard folder."""
    parts = os.path.normpath(path).split(os.sep)
    return (path.endswith(KEYBOARD_SUFFIXES)
            and any(a == 'reference' and b == 'keyboard' for a, b in zip(parts, parts[1:])))


def discover(root):
    """Repo-relative paths to lint, sorted: design/**/*.md, design/reference/**/*.css and
    design/reference/keyboard/**/*.{js,html}, minus the skipped ones."""
    out = []
    design = os.path.join(root, 'design')
    for dirpath, dirnames, filenames in os.walk(design):
        dirnames[:] = sorted(d for d in dirnames if not d.startswith('.') and d != '__pycache__')
        for f in filenames:
            rel = os.path.relpath(os.path.join(dirpath, f), root)
            parts = rel.split(os.sep)
            if is_skipped(rel):
                continue
            if (f.endswith('.md') or (f.endswith('.css') and parts[:2] == ['design', 'reference'])
                    or (f.endswith(('.js', '.html')) and parts[:3] == ['design', 'reference', 'keyboard'])):
                out.append(rel)
    return sorted(out)


def known_tokens(core, resolved_default):
    """{namespace: set of names} for markdown references."""
    def kb_and_desktop(kb, desktop):
        return set(kb) | {'desktop-' + k for k in desktop}
    return {
        'color': (set(resolved_default['colors']) & set(COLOR_KEYS)) | set(color_aliases(core)),
        'radius': kb_and_desktop(next(iter(core['radius'].values())), next(iter(core['radius-desktop'].values()))),
        'weight': set(core['weight']),
        'shadow': set(core['shadow']),
        'desktop': set(core['desktop']),
        'space': set(core['space']),
        'type': kb_and_desktop(core['type'], core['type-desktop']),
        'motion': kb_and_desktop(core['motion'], core['motion-desktop']),
        'size': kb_and_desktop(core['size'], core['size-desktop']),
        'image': set(core['image']),
        'fixed': set(core['fixed']),
    }


def _lint_md(path, text, known):
    out = []
    fenced = False
    for n, line in enumerate(text.split('\n'), 1):
        if _FENCE.match(line):
            fenced = not fenced
            continue
        if fenced:
            continue
        for span in _SPAN.findall(line):
            tok = span.strip()
            m = _REF.fullmatch(tok)
            if m:
                ns, name = m.groups()
                if name not in known[ns] and name not in FILE_EXTENSIONS:
                    out.append('%s:%d: unknown token `%s`' % (path, n, tok))
                continue
            m = _HUE.fullmatch(tok)
            if m and m.group(1) is not None and m.group(1) not in HUE_PARTS:
                out.append('%s:%d: unknown token `%s` (hue parts are hue, hue.fill, hue.edge, hue.on)' % (path, n, tok))
    return out


def _line_of(text, pos):
    return text.count('\n', 0, pos) + 1


def _blank(pattern, text):
    """Replace every match with spaces, keeping line breaks so line numbers stay right."""
    return pattern.sub(lambda m: re.sub(r'[^\n]', ' ', m.group(0)), text)


class _FontRule:
    def __init__(self, core):
        self.kb_types = set(core['type'])
        self.sizes = sorted({t['size'] for t in core['type'].values()})
        self.allowed = ', '.join('%dpx' % s for s in self.sizes)

    def size_ok(self, value):
        v = value.replace('!important', '').strip()
        m = re.fullmatch(r'(\d+)px', v)
        if m:
            return int(m.group(1)) in self.sizes
        m = _TYPE_VAR.fullmatch(v)
        return bool(m) and m.group(1) in self.kb_types

    def problem(self, prop, value):
        """None if the value of font-size / font (shorthand) is on the keyboard scale, else a message."""
        v = value.strip()
        if '${' in v:
            return 'font size %s is computed; use a keyboard type size (%s) or var(--m80-type-<name>-size)' \
                % (v, self.allowed)
        if prop == 'font-size':
            return None if self.size_ok(v) else 'font-size %s is not a keyboard type size (%s)' % (v, self.allowed)
        tv = _TYPE_VAR.search(v)
        lm = _LENGTH.search(v)
        if tv:
            ok, size = tv.group(1) in self.kb_types, tv.group(0)
        elif lm:
            ok, size = self.size_ok(lm.group(0)), lm.group(0)
        else:
            return None  # font: inherit, a system font keyword, or a single var(): nothing to check here
        return None if ok else 'font size %s is not a keyboard type size (%s)' % (size, self.allowed)


def _keyboard_font_sizes(path, text, rule):
    """[(line, message)] for the font sizes in a keyboard reference file (comments already blanked)."""
    found = {}  # start offset -> (line, message); a declaration inside a JS string is found once
    for m in _DECL.finditer(text):
        msg = rule.problem(m.group(1), m.group(2))
        found[m.start()] = (_line_of(text, m.start()), msg)
    if path.endswith(('.js', '.html')):
        for m in _JS_QUOTED.finditer(text):
            if m.start() not in found:
                prop = 'font-size' if (m.group(1) or m.group(2)) == 'fontSize' else 'font'
                found[m.start()] = (_line_of(text, m.start()), rule.problem(prop, m.group(4)))
        for m in _JS_EXPR.finditer(text):
            if m.start() in found:
                continue
            expr = m.group(3).strip()
            if expr[0].isdigit():
                prop = 'font-size' if (m.group(1) or m.group(2)) == 'fontSize' else 'font'
                msg = rule.problem(prop, expr)
            else:
                msg = 'font size %s is computed; use a keyboard type size (%s) or var(--m80-type-<name>-size)' \
                    % (expr, rule.allowed)
            found[m.start()] = (_line_of(text, m.start()), msg)
    return [found[k] for k in sorted(found) if found[k][1]]


def _lint_reference(path, text, variables, core):
    text = _blank(_COMMENT, text)
    if path.endswith('.html'):
        text = _blank(_HTML_COMMENT, text)
    if path.endswith(('.js', '.html')):
        text = _blank(_LINE_COMMENT, text)
    found = []
    if path.endswith('.css'):
        found += [(_line_of(text, m.start()), 'unknown variable %s' % m.group(1))
                  for m in _VAR.finditer(text) if m.group(1) not in variables]
    if _is_keyboard(path):
        found += _keyboard_font_sizes(path, text, _FontRule(core))
    return ['%s:%d: %s' % (path, n, msg) for n, msg in sorted(found, key=lambda f: f[0])]


def lint_paths(paths, core, resolved_default, root=None):
    """Findings for the given files (markdown, reference CSS, keyboard reference JS and HTML; other files are
    ignored). Paths are relative to root if it is given."""
    known = known_tokens(core, resolved_default)
    variables = set(css_variables(core, resolved_default))
    out = []
    for p in paths:
        if is_skipped(p):
            continue
        full = os.path.join(root, p) if root else p
        if p.endswith('.md'):
            with open(full, encoding='utf-8') as f:
                out += _lint_md(p, f.read(), known)
        elif p.endswith('.css') or _is_keyboard(p):
            with open(full, encoding='utf-8') as f:
                out += _lint_reference(p, f.read(), variables, core)
    return out
