# Channel 3: plugins

Install / enable / disable / uninstall / list. Capability: `"plugins"`.
Framing and shared rules: [`README.md`](README.md). No golden frames of its own yet.

A plugin package is a directory `/plugins/<id>/` on the SD card containing `manifest.json`, an optional
`device.wasm` (runs on the keyboard), assets, and — on the host only — an optional `host.wasm`.

| method | name | request | response |
|---|---|---|---|
| 1 | LIST | — | `{"plugins": [{"id", "name", "ver", "enabled": bool, "running": bool, "has_device": bool}]}` |
| 2 | ENABLE | `{"id"}` | `{}` |
| 3 | DISABLE | `{"id"}` | `{}` |
| 4 | UNINSTALL | `{"id"}` | `{}` |
| 5 | RESCAN | — | `{}` (after files were uploaded under `/plugins/<id>/`) |

Installation = upload the package files via the files channel ([`chan-2-files.md`](chan-2-files.md)), then
RESCAN + ENABLE. Plugin halves exchange opaque CBOR over a dynamic channel obtained with `control.OPEN`
([`chan-0-control.md`](chan-0-control.md)); `method` and payload on dynamic channels are defined by the plugin.

**Plugin model** (normative; `docs/contracts/profiles/README.md` "Plugins and profiles"): a package is installed
once on the keyboard and shared by every computer (install, upgrade, UNINSTALL act for every computer); whether a
plugin is turned on, and its settings, are per computer and travel in the computer's profile as the reserved
section `plugins`; a plugin's computer half is installed per computer, and a plugin whose computer half the current
computer lacks is "computer part not installed" there. Until the plugin runtime wave defines that section, ENABLE
and DISABLE above keep their built meaning: on or off on the keyboard for every computer.
