"""Cross-stack, @name@: the real m80d against the emulated firmware (scaffolded; replace with the contract's
cross-stack scenario). Uses the session-wide `stack` (tests/crossstack/conftest.py); mark scenarios that restart
m80d or the device `@pytest.mark.disruptive`."""


def test_@name@_namespace_is_served(stack):
    assert stack.m80d.ipc.call('@name@.get') == {}
