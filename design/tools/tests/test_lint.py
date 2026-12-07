import os
import subprocess
import sys

import pytest

from m80design import lint
from m80design.resolve import resolve

from conftest import ROOT


@pytest.fixture
def resolved_default(graphite, core):
    return resolve(graphite, core)


@pytest.fixture
def run(tmp_path, core, resolved_default):
    def _run(rel, text):
        p = tmp_path / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)
        return lint.lint_paths([str(p)], core, resolved_default)
    return _run


def test_unknown_colour_token_reported_with_file_and_line(run, tmp_path):
    out = run('design/foundations/colour.md', '# Colour\n\nText uses `color.text`.\nBroken: `color.nope` here.\n')
    assert len(out) == 1
    path = str(tmp_path / 'design/foundations/colour.md')
    assert out[0].startswith(path + ':4:')
    assert 'color.nope' in out[0]


@pytest.mark.parametrize('tok', [
    'color.text', 'color.hue-red-fill', 'color.on-accent', 'hue', 'hue.fill', 'hue.edge', 'hue.on',
    'radius.tile', 'radius.badge', 'radius.desktop-panel', 'space.1', 'space.4', 'space.8',
    'type.text-s', 'type.num-m', 'type.clock-l', 'type.desktop-body', 'motion.flash', 'motion.toast',
    'motion.desktop-hover', 'size.margin', 'size.touch-min', 'size.canvas', 'image.panel', 'image.text-2',
    'fixed.bg', 'fixed.ambient-clock', 'color.hue-neutral', 'color.hue-neutral-fill', 'color.hue-neutral-edge',
    'color.hue-neutral-on', 'image.hue-red', 'image.hue-pink', 'weight.regular', 'weight.bold', 'size.desktop-sidebar',
    'size.desktop-segment-gap', 'size.desktop-control-s', 'size.desktop-focus-ring', 'size.desktop-focus-gap',
    'shadow.desktop-float', 'desktop.scrim', 'color.on-error',
    'motion.desktop-ease-enter', 'motion.desktop-ease-leave', 'type.desktop-title',
    'size.boot-segment', 'size.boot-gap', 'size.boot-ring', 'motion.boot-min', 'motion.boot-hold', 'motion.boot-pulse',
    'motion.boot-stage-hint', 'motion.boot-long', 'motion.boot-travel',
    'motion.sound-close', 'motion.hud',
])
def test_known_tokens_pass(run, tok):
    assert run('design/patterns/x.md', 'Uses `%s`.\n' % tok) == []


@pytest.mark.parametrize('tok', [
    'color.nope', 'color.hue-cyan', 'hue.red', 'hue.fil', 'radius.huge', 'radius.desktop-tile', 'space.7',
    'space.16', 'space.x', 'color.hue-neutral-glow', 'image.hue-cyan', 'image.hue-neutral',
    'weight.heavy', 'size.desktop-gutter', 'size.sidebar', 'shadow.float', 'desktop.overlay', 'color.on-warn',
    'motion.desktop-ease', 'motion.ease-enter',
    'type.text-l', 'type.num-xl', 'motion.fade', 'size.gutter', 'image.bg', 'fixed.accent',
])
def test_unknown_tokens_fail(run, tok):
    out = run('design/patterns/x.md', 'line one\nUses `%s`.\n' % tok)
    assert len(out) == 1 and ':2:' in out[0] and tok in out[0]


def test_non_token_code_spans_are_ignored(run):
    text = ('Placeholders like `color.<key>` and `radius.<name>`, words like `type`, `color` and `size`,\n'
            'files like `core.json`, and calls like `size.of(x)` are not token references.\n'
            '```\n`color.nope` inside a fenced block is example code\n```\n')
    assert run('design/README.md', text) == []


def test_several_findings_on_several_lines(run):
    out = run('design/screens/keyboard/home.md', '`color.a`\n\n`space.7` and `type.huge`\n')
    assert len(out) == 3
    assert ':1:' in out[0] and ':3:' in out[1] and ':3:' in out[2]


def test_off_scale_font_size_in_keyboard_css(run, tmp_path):
    css = '.a{font-size:14px}\n.b{font-size:15px}\n.c { font-size: 28px; }\n'
    out = run('design/reference/keyboard/kb.css', css)
    assert len(out) == 1
    assert out[0].startswith(str(tmp_path / 'design/reference/keyboard/kb.css') + ':2:')
    assert '15px' in out[0]


@pytest.mark.parametrize('decl', [
    'font-size:14px', 'font-size:20px', 'font-size:28px', 'font-size:44px', 'font-size:78px', 'font-size:136px',
    'font-size: var(--m80-type-num-m-size)', 'font: 600 136px/1 var(--m80-type-clock-l-family)',
    'font: 500 20px "Geist"',
])
def test_on_scale_font_sizes_pass(run, decl):
    assert run('design/reference/keyboard/kb.css', '.x{%s}\n' % decl) == []


@pytest.mark.parametrize('decl', [
    'font-size:15px', 'font-size: 1.2em', 'font-size:12px', 'font-size: calc(14px + 2px)', 'font: 500 32px Geist',
    'font-size: var(--m80-size-margin)', 'font-size:13.5px',
])
def test_off_scale_font_sizes_fail(run, decl):
    out = run('design/reference/keyboard/kb.css', '.x{%s}\n' % decl)
    assert len(out) == 1, out


def test_desktop_css_has_no_keyboard_font_rule(run):
    assert run('design/reference/desktop/app.css', '.x{font-size:13.5px}\n') == []


def test_unknown_css_variable_reported(run):
    out = run('design/reference/keyboard/kb.css', '.x{\n  color: var(--m80-text);\n  background: var(--m80-nope);\n}\n')
    assert len(out) == 1 and ':3:' in out[0] and '--m80-nope' in out[0]
    assert run('design/reference/desktop/app.css', '.x{border-radius:var(--m80-radius-desktop-panel)}\n') == []


def test_empty_set_has_no_findings(core, resolved_default):
    assert lint.lint_paths([], core, resolved_default) == []


def test_discover_skips_spec_and_explorations(tmp_path, core, resolved_default):
    bad = 'Uses `color.nope`.\n'
    for rel in ('design/SPEC.md', 'design/explorations/notes.md', 'design/explorations/x/y.md',
                'design/explorations/directions.css'):
        p = tmp_path / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(bad if rel.endswith('.md') else '.x{font-size:15px}\n')
    assert lint.discover(str(tmp_path)) == []
    (tmp_path / 'design/foundations').mkdir(parents=True)
    (tmp_path / 'design/foundations/type.md').write_text(bad)
    (tmp_path / 'design/reference/keyboard').mkdir(parents=True)
    (tmp_path / 'design/reference/keyboard/kb.css').write_text('.x{font-size:15px}\n')
    (tmp_path / 'design/reference/keyboard/screens.js').write_text('// keyboard script\n')
    (tmp_path / 'design/reference/keyboard/index.html').write_text('<p>keyboard page</p>\n')
    (tmp_path / 'design/reference/desktop').mkdir(parents=True)
    (tmp_path / 'design/reference/desktop/app.js').write_text('// desktop script: no keyboard font rule\n')
    (tmp_path / 'design/reference/render.py').write_text('# not linted\n')
    found = lint.discover(str(tmp_path))
    assert found == [os.path.join('design', 'foundations', 'type.md'),
                     os.path.join('design', 'reference', 'keyboard', 'index.html'),
                     os.path.join('design', 'reference', 'keyboard', 'kb.css'),
                     os.path.join('design', 'reference', 'keyboard', 'screens.js')]
    # lint_paths skips the excluded files even when handed them directly
    direct = [str(tmp_path / 'design/SPEC.md'), str(tmp_path / 'design/explorations/notes.md')]
    assert lint.lint_paths(direct, core, resolved_default) == []


def test_discover_on_a_tree_without_design_docs(tmp_path):
    assert lint.discover(str(tmp_path)) == []


def test_lint_cli_reports_and_fails(tmp_path):
    import shutil
    shutil.copytree(os.path.join(ROOT, 'design', 'tokens'), tmp_path / 'design' / 'tokens')
    shutil.copytree(os.path.join(ROOT, 'design', 'assets', 'wallpapers'), tmp_path / 'design' / 'assets' / 'wallpapers')
    (tmp_path / 'design/foundations').mkdir(parents=True)
    (tmp_path / 'design/foundations/colour.md').write_text('ok `color.text`\nbad `color.nope`\n')
    p = subprocess.run([sys.executable, os.path.join(ROOT, 'tools', 'gen_tokens.py'), '--root', str(tmp_path),
                        '--lint'], capture_output=True, text=True)
    assert p.returncode == 1
    assert os.path.join('design', 'foundations', 'colour.md') + ':2:' in p.stdout


def test_selector_named_font_is_not_a_declaration(run):
    css = '.font:hover{margin:15px}\n.font-size:hover{padding:15px}\n'
    assert run('design/reference/keyboard/kb.css', css) == []


def test_css_comments_are_ignored_and_lines_kept(run):
    css = '/* font-size: 15px;\n   var(--m80-nope) */\n.x{font-size:17px}\n'
    out = run('design/reference/keyboard/kb.css', css)
    assert len(out) == 1 and ':3:' in out[0] and '17px' in out[0]


# ---- font sizes set from keyboard JavaScript and HTML -------------------------------------------------------------

def test_js_font_sizes(run, tmp_path):
    js = ("const a = `<b style=\"font-size:15px\">x</b>`;\n"      # 1: off scale in a template string
          "const b = '<i style=\"font-size:28px\">';\n"            # 2: on scale
          "el.style.font = '500 32px Geist';\n"                     # 3: off scale shorthand
          "el.style.fontSize = '13px';\n"                           # 4: DOM property
          "const c = {fontSize: '20px'};\n"                         # 5: on scale
          "const d = `font: 600 136px/1 var(--m80-type-clock-l-family)`;\n"  # 6: on scale
          "// font-size: 15px in a comment\n"                       # 7: ignored
          "const u = 'https://example.invalid/x'; const e = 'font-size:12px';\n")  # 8: a URL is not a comment
    out = run('design/reference/keyboard/screens.js', js)
    path = str(tmp_path / 'design/reference/keyboard/screens.js')
    assert [o[len(path) + 1:].split(':', 1)[0] for o in out] == ['1', '3', '4', '8'], out


def test_js_computed_font_size_is_reported(run):
    out = run('design/reference/keyboard/screens.js', 'const s = `<b style="font-size:${px}px">`;\n'
                                                      'el.style.fontSize = size + "px";\n')
    assert len(out) == 2 and all('computed' in o for o in out), out


def test_js_token_font_size_passes(run):
    assert run('design/reference/keyboard/screens.js',
               'const s = `<b style="font-size: var(--m80-type-num-m-size)">`;\n') == []


def test_html_font_sizes(run, tmp_path):
    html = ('<style>\n'
            '  .a { font: 14px/20px system-ui; }\n'      # 2: on scale
            '  .b { font-size: 15px; }\n'                # 3: off scale
            '</style>\n'
            '<!-- <p style="font-size: 9px"> -->\n'      # 5: comment
            '<p style="color: red; font-size: 13px">x</p>\n'  # 6: off scale attribute
            "<p style='font-size:44px'>y</p>\n")         # 7: on scale
    out = run('design/reference/keyboard/index.html', html)
    path = str(tmp_path / 'design/reference/keyboard/index.html')
    assert [o[len(path) + 1:].split(':', 1)[0] for o in out] == ['3', '6'], out


def test_js_outside_keyboard_reference_is_not_checked(run):
    assert run('design/reference/desktop/app.js', "el.style.fontSize = '13px';\n") == []


def test_js_variables_named_font_are_not_font_sizes(run):
    js = ("let font = pickFont();\n"
          "const fontSize = 3;\n"
          "if (fontSize == 3) font = other;\n"
          "const label = 'Display font: Geist';\n")
    assert run('design/reference/keyboard/screens.js', js) == []


def test_js_object_key_with_computed_value_is_reported(run):
    out = run('design/reference/keyboard/screens.js', 'const st = {fontSize: big ? a : b};\n')
    assert len(out) == 1 and 'computed' in out[0]


@pytest.mark.parametrize('name', ['desktop.css', 'type.md', 'motion.md', 'image.png', 'size.json', 'desktop.js',
                                  'color.html', 'shadow.svg'])
def test_file_names_are_not_token_references(run, name):
    assert run('design/reference/README.md', 'See `%s` for details.\n' % name) == []


def test_no_token_name_looks_like_a_file_extension(core, resolved_default):
    for ns, names in lint.known_tokens(core, resolved_default).items():
        assert not names & lint.FILE_EXTENSIONS, ns
