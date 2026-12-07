# Feature templates

Used by `tools/new-feature.sh <name> [--chan N]` (see `docs/EXTENDING.md`). Each directory mirrors the
repository layout and is copied with substitutions:

| directory | copied | contents |
|---|---|---|
| `contract/` | always | contract skeleton `docs/contracts/<name>/` |
| `contract-chan/` | with `--chan` | `channel.md`, wire-vector definitions, `docs/protocol/chan-<n>-<name>.md` stub |
| `firmware/` | always | `firmware/components/<name>/` (self-registering component + host tests) |
| `firmware-chan/` | with `--chan` | the component's channel handler + an emulator test |
| `service/` | always | `m80d` feature, `m80-ipc` namespace, `m80ctl` subcommand, IPC doc, e2e test |
| `service-chan/` | with `--chan` | `m80-proto` channel module, `m80-sim` channel |
| `ui/` | always | `host/ui/src/features/<name>/` (client + mock slice, route, screen, test) |
| `crossstack/` | always | `tests/crossstack/test_<name>.py` |

Placeholders — in paths: `__name__` (feature id), `__Name__` (PascalCase), `__chan__`; in contents: `@name@`, `@Name@`,
`@NAME@` (upper case), `@chan@` (channel number, `*-chan/` only). A freshly scaffolded feature builds and passes
every suite without other edits, and changes no existing behaviour (no HELLO capability, no nav change beyond its
own route).
