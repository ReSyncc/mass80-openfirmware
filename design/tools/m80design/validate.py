"""Validation of a resolved theme (SPEC 6.4). A theme that fails is never applied or shipped.

Every check runs on RGB565-snapped values (the input is snapped again here, which changes nothing for a resolved
theme and protects against a hand-made colour table). Thresholds come from core.json "validate".

Rules (each finding is "<rule>: <what>", naming the colour keys involved):
  text-contrast      text on bg, surface, surface-2, raise       >= validate.text   (WCAG 2 ratio; pressed and
                                                                                     selected states use raise)
  muted-contrast     muted on bg, surface, surface-2             >= validate.muted
  hue-contrast       each hue on surface and on its own fill     >= validate.hue
  on-contrast        on-accent on accent, each hue's on on it,   >= validate.on
                     on-error (bg) on error
The neutral hue (index 0) is checked like the others through the tokens core.json "hue-neutral" names for it; its
findings read e.g. "hue-neutral (text-2) on hue-neutral-fill (raise)".
  distinct-surfaces  bg, surface, surface-2, raise are four different colours
  surface-step       |L*| of bg->surface, surface->surface-2, surface-2->raise   >= validate.surface-step
  line-step          |L*| of line against surface and against bg                >= validate.line-step
"""
from . import color
from .resolve import COLOR_KEYS, HUES, color_aliases

SURFACES = ('bg', 'surface', 'surface-2', 'raise')


def validate(resolved, core):
    """[] when the theme is valid, otherwise one human-readable finding per failed check."""
    return [f['message'] for f in validate_findings(resolved, core)]


def validate_findings(resolved, core):
    """The same findings, in the same order, as {"rule", "keys", "message"}: keys are the colour tokens compared (a
    neutral hue alias is given as the token it names) and message is exactly the string validate() returns."""
    th = core['validate']
    cols = resolved.get('colors', {}) if isinstance(resolved, dict) else {}
    missing = [k for k in COLOR_KEYS if k not in cols]
    if missing:
        return [_finding('format', missing, 'missing colours %s' % ', '.join(missing))]
    try:
        c = {k: color.snap565(cols[k]) for k in COLOR_KEYS}
    except ValueError as e:
        return [_finding('format', [k for k in COLOR_KEYS if not _is_colour(cols[k])], str(e))]
    out = []

    alias = color_aliases(core)

    def name(k):
        return '%s (%s)' % (k, alias[k]) if k in alias else k

    def ratio(rule, fg, bg, need):
        tf, tb = alias.get(fg, fg), alias.get(bg, bg)
        r = color.contrast(c[tf], c[tb])
        if r < need:
            out.append(_finding(rule, [tf, tb], '%s on %s is %.2f:1, needs %s:1' % (name(fg), name(bg), r, need)))

    def step(rule, a, b, need):
        d = abs(color.lstar(c[a]) - color.lstar(c[b]))
        if d < need:
            out.append(_finding(rule, [a, b], '%s and %s differ by %.2f L*, need %s' % (a, b, d, need)))

    for bg in ('bg', 'surface', 'surface-2', 'raise'):
        ratio('text-contrast', 'text', bg, th['text'])
    for bg in ('bg', 'surface', 'surface-2'):
        ratio('muted-contrast', 'muted', bg, th['muted'])
    for h in HUES + ('neutral',):
        ratio('hue-contrast', 'hue-' + h, 'surface', th['hue'])
        ratio('hue-contrast', 'hue-' + h, 'hue-%s-fill' % h, th['hue'])
    ratio('on-contrast', 'on-accent', 'accent', th['on'])
    for h in HUES + ('neutral',):
        ratio('on-contrast', 'hue-%s-on' % h, 'hue-' + h, th['on'])
    ratio('on-contrast', 'on-error', 'error', th['on'])  # content on a solid error block uses bg
    for i, a in enumerate(SURFACES):
        for b in SURFACES[i + 1:]:
            if c[a] == c[b]:
                out.append(_finding('distinct-surfaces', [a, b], '%s and %s are the same colour (%s) after snapping'
                                    % (a, b, color.fmt(c[a]))))
    for a, b in zip(SURFACES, SURFACES[1:]):
        step('surface-step', a, b, th['surface-step'])
    step('line-step', 'line', 'surface', th['line-step'])
    step('line-step', 'line', 'bg', th['line-step'])
    return out


def _finding(rule, keys, what):
    return {'rule': rule, 'keys': list(keys), 'message': '%s: %s' % (rule, what)}


def _is_colour(v):
    try:
        color.snap565(v)
        return True
    except ValueError:
        return False
