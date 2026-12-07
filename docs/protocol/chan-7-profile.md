# Channel 7: profile

Specified by the feature contract [`docs/contracts/profiles/channel.md`](../contracts/profiles/channel.md) (methods,
payloads, limits, errors; behaviour in [`docs/contracts/profiles/README.md`](../contracts/profiles/README.md)); framing
and shared rules: [`README.md`](README.md). HELLO capability `"profile"`. Golden frames:
`docs/contracts/profiles/fixtures/vectors.json`.

Built on both sides since the wave-2 integration: m80fw `firmware/components/profile/`, m80d
`host/crates/m80d/src/features/profile/`, m80-sim `host/crates/m80-sim/src/chan/profile.rs`; cross-stack scenarios in
`tests/crossstack/test_profile.py`.
