# Contract: @name@

Behaviour: TODO (design doc). Feature id `@name@`. Device channel: none (or see `channel.md`).

## Lanes and ownership

Scaffolded by `tools/new-feature.sh`; each lane changes only these paths (`docs/EXTENDING.md`). Registry lines
are appended once, by the scaffold, before the lanes branch.

| lane | branch | may touch |
|---|---|---|
| firmware | `@name@-fw` | `firmware/components/@name@/**` (incl. `test_host/`), `tests/test_m80fw_@name@*.py` |
| service | `@name@-host` | `host/crates/m80d/src/features/@name@/**`, `host/crates/m80-ipc/src/api/@name@.rs`, `host/crates/m80ctl/src/cmd/@name@.rs`, `host/crates/m80-proto/src/chan/@name@.rs` + `host/crates/m80-proto/tests/golden_@name@.rs` and `host/crates/m80-sim/src/chan/@name@.rs` (if it has a channel), `host/tests/@name@*.rs`, `host/docs/ipc/@name@.md` |
| ui | `@name@-ui` | `host/ui/src/features/@name@/**` |
| integration | maintainer | `tests/crossstack/test_@name@.py`, this contract, `docs/protocol/chan-<n>-@name@.md` |

## Acceptance tests

Firmware: TODO. Service: TODO. UI: TODO. Cross-stack: TODO.
