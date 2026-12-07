# Channel 255: log

Device log lines. Framing and shared rules: [`README.md`](README.md). Golden frames:
[`vectors/log.json`](vectors/log.json) (the required keys) and [`vectors/diag.json`](vectors/diag.json) (the optional
keys and the drop marker; why a separate file: see the header of `tools/m80link_vectors/diag.py`).

| method | name | dir | payload |
|---|---|---|---|
| 1 | LINE | dev→host EVT | `{"lvl": uint, "tag": text, "msg": text, "ms": uint?, "trunc": bool?, "dropped": uint?}` |

`lvl` follows the ESP-IDF convention: 1 error, 2 warn, 3 info, 4 debug, 5 verbose.

| key | | meaning |
|---|---|---|
| `lvl` | required | level, 1..5 |
| `tag` | required | the component that logged the line (ESP-IDF tag), at most 24 bytes; `""` for text logged without a tag |
| `msg` | required | the message, without the level / timestamp / tag prefix and without the line end; at most 180 bytes |
| `ms` | optional | when the line was logged: milliseconds since the device started (the ESP-IDF log timestamp). Lines sent late (see "Backlog") keep their own time |
| `trunc` | optional | `true`: `msg` was cut and ends in `...` |
| `dropped` | optional | this LINE is a **drop marker**: that many lines were lost at this point of the stream (see "Drop accounting") |

Hosts need `lvl`, `tag` and `msg` and ignore the other keys (README: unknown keys MUST be ignored). The reference host
does exactly that: m80d's log feature (`host/crates/m80d/src/features/log`, typed payload
`host/crates/m80-proto/src/chan/log.rs`) decodes the three required keys, writes the line to its own log (target
`device`) and publishes it on the IPC topic `log` (`device.log` {lvl, tag, msg}; `m80ctl watch --log`). A LINE whose
payload does not decode (for example text that is not valid UTF-8) is dropped there silently, which is why devices
must follow "Text" below.

## Rules for the device (normative; added with the first device implementation, m80fw `services/logfwd.c`)

* **When.** LINE events go only to a host session: after the device has answered a control HELLO in this boot -- on a
  transport with sessions (USB CDC: the host opening the port) a HELLO in the current session --, while it treats the
  host as linked (README "Liveness": a valid frame within the last 15 s), and never ahead of the HELLO response. A
  device in safe mode starts no link and sends nothing. A host that wants no log sets the level to 0 (below).
* **Lowest priority.** Log traffic uses the gaps in the host's own traffic: m80fw sends LINE events only once the host
  has sent no frame for 100 ms, so they never interleave with a request burst, a file transfer or a reply the host is
  waiting for, and not while the transport is refusing frames (after any refused frame: once a frame gets through
  again, or after 1 s), so a host that stopped reading does not find its buffer filled with log lines in front of
  the replies it waits for. With m80d's STATS stream (one event per second, at most four) that leaves most of every
  second.
* **Backlog.** The device keeps the lines it logs in a bounded buffer from early in its start-up on (m80fw: right after
  the safe-mode decision; 8 KB). Lines logged while no host is linked wait there and are sent once one is, oldest
  first, then new lines as they are logged. Every line is sent at most once per boot: a session that starts later
  gets what has not been sent yet, there is no replay. m80fw also puts the two lines its safe-mode decision printed
  before the buffer existed (`safemode: boot: ...`, `safemode: M-Panel at start-up: ...`) at the head of the buffer;
  their `ms` is the time of that copy, a few milliseconds after the console's.
* **Order.** Lines are sent in the order they entered the buffer: for one task, the order it logged them; across
  tasks, the order their copies were stored (which can differ from the console's order for lines logged at the same
  moment). `seq` is the link's free-running EVT counter, shared with other channels.
* **Overflow.** When the buffer is full, new lines are dropped and the stored ones kept (the start-up lines are the
  ones diagnostics need most); there is no waiting.
* **Drop accounting.** Every line the device loses -- buffer full, all formatting buffers busy, or a payload the link
  rejected -- is counted and reported where it happened: right before the next LINE that is sent, a drop marker
  `{"lvl": 2, "tag": "logfwd", "msg": "<n> log line(s) dropped here", "dropped": <n>}` with the number lost since the
  previous LINE; if nothing follows, the marker is sent on its own. A line logged from an interrupt is never
  formatted or stored, only counted (no lock is taken there); it is reported in the next marker the device sends,
  since its place in the stream is not known. A host that shows only `lvl` / `tag` / `msg` still shows the marker as a warning. Lines the level
  filter excludes are not losses and are not reported. Lines the device's sending task logs while it sends log lines
  are not kept at all (no feedback loop), and not reported either; they are counted in `dbg.log` `suppressed`.
* **Rate limit.** Log traffic is bounded so that every other channel keeps working while a component floods the log:
  m80fw sends at most 4096 payload bytes per second on average (a token bucket that holds 4096 bytes) and at most 16
  LINE events per 100 ms; lines beyond that wait in the buffer, where overflow drops them as above. A LINE the
  transport does not take (USB host not reading) is kept and offered again later (see "Lowest priority") -- not
  counted as lost.
* **Truncation.** `msg` is at most 180 bytes and `tag` at most 24, so that every LINE (with `ms` and `trunc`) fits a
  frame at the smallest `max_frame` a host may negotiate (256). A longer message is cut at a UTF-8 character boundary
  and ends in `...` (the three dots count towards the 180) with `"trunc": true`; a longer tag is cut without a mark.
* **Text.** `tag` and `msg` are valid UTF-8 (CBOR text; see above): a byte that is not part of a valid UTF-8 sequence
  and every control character but tab becomes `?`, a line break inside a message a space. ANSI colour sequences
  around the line are removed. Text logged without the ESP-IDF prefix (`X (ms) tag: `) is sent as `msg` with
  `"tag": ""`, its format's level (else 3) and no `ms`.
* **Console.** Forwarding never changes the device's own console output (UART / USB-Serial-JTAG): every line is
  written there exactly as before; the link gets a copy.

## Level filter: `dbg.log`

Through control GET / SET (`chan-0-control.md`; `dbg.` keys are diagnostics):

* `SET dbg.log {"level": 0..5}` -- forward lines with `lvl <= level`. Default **3** (info and above); **0** forwards
  nothing and stops capturing (lines already stored wait until the level is raised again). Not persisted: every boot
  starts at 3. The filter selects among the lines the firmware logs; it does not make the firmware log more (m80fw
  logs at info, so 4 and 5 add nothing by themselves). Lowering the level also applies to lines already stored.
  Anything else: ERR 2.
* `GET dbg.log` -- `{"level", "started", "captured", "sent", "markers", "dropped", "filtered", "suppressed", "isr",
  "busy", "retries", "pending", "used", "size", "high_water"}`: whether capture runs; lines stored, LINEs sent, markers
  sent, lines lost (of which `isr` logged from an interrupt and `busy` with every formatting buffer in use), lines
  excluded by the level, lines not kept while sending, sends the transport refused (the line was kept); lines waiting;
  buffer bytes in use, buffer size, highest use.
* Emulator and test builds only: `SET dbg.log {"flood": n}` logs n lines (error, warning, info in turn, tag
  `logfwd.flood`) from a low-priority task, for the rate-limit tests; ERR 3 while one runs, ERR 8 in the `hw` image.
