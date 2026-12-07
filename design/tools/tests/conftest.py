"""Shared fixtures: put design/tools on sys.path and load the real token files."""
import copy
import json
import os
import sys

import pytest

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
TOOLS = os.path.join(ROOT, 'design', 'tools')
if TOOLS not in sys.path:
    sys.path.insert(0, TOOLS)

THEMES_DIR = os.path.join(ROOT, 'design', 'tokens', 'themes')
CORE_PATH = os.path.join(ROOT, 'design', 'tokens', 'core.json')
SHIPPED = ('graphite', 'slate', 'midnight', 'ember', 'paper')


@pytest.fixture(scope='session')
def root():
    return ROOT


@pytest.fixture(scope='session')
def core():
    with open(CORE_PATH) as f:
        return json.load(f)


@pytest.fixture(scope='session')
def _sources():
    from m80design.resolve import load_source
    return {tid: load_source(os.path.join(THEMES_DIR, tid + '.json')) for tid in SHIPPED}


@pytest.fixture
def sources(_sources):
    """The five shipped theme sources, deep-copied so a test may edit them."""
    return copy.deepcopy(_sources)


@pytest.fixture
def graphite(sources):
    return sources['graphite']
