# First flash: the session, step by step

The first time m80fw goes onto the real keyboard.
You run every command yourself; nothing here is done for you in the background.

> **These tools have run on one keyboard only, its owner's.**
> The first flash put m80fw 0.1.0 on it (sections 1–5
> and 6A; `catch.sh` got it into download mode afterwards),
> and a guided update (Part 2, m80fw 0.1.1) and later
> updates with `scripts/update.sh` (up to 0.4.0) followed.
> Section 7 (back to stock) is not confirmed on hardware.
> On any other keyboard, treat every step as unproven.
> Read every "Expect" before you run the step.
>
> **m80fw is installed already?** Then this part is not for
> you: go to [Part 2](#part-2-updating-m80fw) (`tools/hw/first-flash.sh --update`).
> After Part 2: [Part 3](#part-3-updating-later-the-short-way), `scripts/update.sh`.

## The guided way: `tools/hw/first-flash.sh`

One Terminal window, in the repository folder:

```sh
tools/hw/first-flash.sh
```

It leads you through sections 1 to 6, one numbered step
at a time. For each step it says what the step does,
whether it reads or WRITES, and what to expect; then it
waits for Enter. It runs the tools with exactly the
arguments on this page, reads their output itself, and
asks you what only you can see (the screen, a tap), with
fixed answers. Each answer leads to this page's own
outcome: PASS, Go on, STOP or Back to stock.

What it does for you:

* It keeps `IMG`, `BAK`, `PORT` and `SHA`. You type none
  of them.
* It runs m80d (window 1) and the start-up recorder
  (window 2) itself, in the right order, and stops them
  when it ends. m80d's output goes to
  `~/m80-first/m80d-session.log`.
* Before a write it shows what will be written, from
  which file, to which port, and the backup it relies on.
  You type the image's 8-character SHA-256 prefix (3.2),
  `RESTORE` (7.3) or `FORGET` (5.6). Anything else
  cancels, and nothing runs.
* It keeps its place in `~/m80-first/guide-state.json`.
  Run it again to go on where it ended. After a STOP it
  repeats that step only when you type `CONTINUE`.
* It writes `~/m80-first/guide-report.txt` and
  a transcript of everything shown and typed. Keep both.
  If you open an issue on the project's repository,
  attach them, but read them first for anything you do
  not want public (folder names, the keyboard's MAC
  address and serial number).

What it does not do: it never builds (1.4 and 1.5 only
check, and tell you the build command), never opens a
port and writes nothing to the keyboard itself. The
tools do the work, as below, and still refuse on their
own.

* `tools/hw/first-flash.sh --status`: where the session
  stands. Runs nothing.
* `tools/hw/first-flash.sh --restore`: section 7, back to
  stock. The guide offers it itself whenever the answer
  is Back to stock.
* `tools/hw/first-flash.sh --from-start`: begin again.
  The old state file is moved aside; the backup and the
  logs are kept.
* `tools/hw/first-flash.sh --update`: Part 2 instead (an
  m80fw is installed; flash a newer one and prove it). It
  has its own folder and never touches `~/m80-first`.

The guide ran once on the owner's keyboard (the first flash,
up to 6B), and its `--update` flow ran once (m80fw 0.1.1). The numbered steps below are what it runs. They
remain the reference, and the manual way if you prefer it
or the guide fails.

## 0. How to use this page

Each step has:

* **Do** — the exact command or action.
* **Expect** — what you should see.
* **If not** — what to do instead.

The "If not" answers are always one of:

* **STOP** — do nothing more. Keep the keyboard plugged in.
  Keep the output of the last command (if you open an issue,
  attach it; check it first for anything you do not want public).
* **Go on** — safe to continue; note it down.
* **Back to stock** — follow section 7.

**Only two steps write firmware to the keyboard:**
step 3.2 (the app only) and step 7.3 (everything back).
Step 5.6 writes one stored setting, and only if a check
tells you to. While m80d runs (section 5 on) it sets the
keyboard's clock and may store its display-sleep
settings on it, as it always does. m80fw itself stores
the M-Panel id 30 s after a good start. Nothing else
writes.

Rules for the whole session:

* Never remove the M-Panel.
* Never flash anything from `firmware/build-test`.
* Never unplug while a tool says `WRITING` or `RESTORING`.
* Cable straight into the Mac. No hub.
* Do not touch the screen while plugging in, except in
  test 6C.
* Do not use the keyboard for anything else until test 6B
  has passed.

Three Terminal windows, all in the repository folder:

* **Window 1** — m80d (from section 5 on).
* **Window 2** — the start-up log recorder (`bootlog.sh`).
* **Window 3** — everything else.

Keep these files (attach them if you open an issue, after
checking them for anything you do not want public):
`~/m80-first/` (logs) and the output of each command.

## 1. Before you start (nothing touches the keyboard)

**1.1 Do** (window 3, once per window):

```sh
IMG=firmware/build-hw/m80fw.bin
BAK=~/m80-backup/stock-0.13.4.bin
mkdir -p ~/m80-backup ~/m80-first
```

If you close window 3 later, type these again.

**1.2 Do:** `pgrep -lx m80d`
**Expect:** nothing printed.
**If not:** another m80d is running. STOP.

**1.3 Do:** `.venv/bin/python -m esptool version`
**Expect:** a line starting `esptool v5.`
**If not:** STOP.

**1.4 Do** (once; takes a while):

```sh
(cd host && cargo build --release -p m80d -p m80ctl)
```

**Expect:** ends with `Finished`, no `error`.
**If not:** STOP.

**1.5 Do:** start Docker Desktop, then
`firmware/build.sh hw` (several minutes; it builds in a
Docker container).
**Expect:** ends with `Project build complete`.
Ignore its hint to run `idf.py flash`. Never run that.
**If not:** STOP.

**1.6 Do:** `tools/hw/preflight.sh`
**Expect:** near the end `image SHA-256: …`,
`short form: …` and `build id: …-hw`, and below them
`PREFLIGHT: OK TO FLASH`.
Write down the `short form:` line. Then type `SHA=`
and its first 8 characters, for example:

```sh
SHA=5e2ef88e
```

Step 3.2 refuses any image whose SHA-256 does not start
with these 8 characters. The `build id` is what the
keyboard reports once this image runs; steps 4.4 and 5.3
compare it for you.
**If not:** `PREFLIGHT: DO NOT FLASH THIS IMAGE` → STOP.
The `STOP` lines above it say why.

## 2. Backup (reads only, about 10 minutes)

**2.1 Do:** on the keyboard: Settings → Enter Flash Mode
→ Confirm.
**Expect:** it restarts and shows its normal screen.

**2.2 Do:** `tools/hw/ports.sh`
(lists the ports; opens none of them)
**Expect:** one line marked `<- the chip's USB console`,
and a last line `PORT=/dev/cu.usbmodem…`.
Type that last line exactly as shown, for example:

```sh
PORT=/dev/cu.usbmodem1401
```

**If not:** `No USB console` → do 2.1 again.
`More than one USB console` → STOP.

**2.3 Do:** `tools/hw/info.sh $PORT`
**Expect:**

* `USB port: … vid:pid=303a:1001`
* `chip: ESP32-P4 v1.3`
* `flash: 8 MB`
* `secure boot: disabled`, `flash encryption: disabled`
* `installed app: smartKeyboard 0.13.4 …`

From now on the screen may freeze or go dark.
That is expected: the chip waits in download mode.
**If not:** STOP. (Nothing was changed. Unplugging and
plugging in brings the stock screen back.)

**2.4 Do:** `tools/hw/backup.sh $PORT $BAK`
**Expect** (a few minutes): two `sha256 pass` lines with
the same value, then `backup written`.
**If not:**

* `already exists; will not overwrite` → a finished
  backup from an earlier try is there (the tool writes
  the files only after two matching reads). Go on with
  2.5; step 3.2 checks it against the keyboard again.
* `REFUSED` or `FAILED` otherwise → nothing was written.
  Unplug, plug in, do 2.1–2.4 once more. Again → STOP.

**2.5 Do:** copy both files to a second place
(USB stick or cloud folder):

* `~/m80-backup/stock-0.13.4.bin`
* `~/m80-backup/stock-0.13.4.bin.json`

Never put them in the repository folder or in git.
Never edit them.

## 3. Flash (WRITES the app to the keyboard)

**3.1** Do not unplug since 2.4.
If you did: do 2.1 and 2.2 again.

**3.2 Do (WRITES):**

```sh
tools/hw/flash-app.sh $PORT $IMG --backup $BAK --yes-flash --expect-sha256 $SHA
```

**Expect,** in this order:

* `image: m80fw 0.4.0 … sha256 …, build id …` — the
  same SHA-256 and build id as in 1.6.
* `device: ESP32-P4 v1.3 MAC …`
* `bootloader (0x2000) and partition table (0x8000)
  match the backup`
* `WRITING … Do not unplug the keyboard.`
* `OK: app written and verified by read-back`

**If not:**

* `REFUSED` → nothing was written. STOP.
  (Unplug and plug in: the stock screen comes back.)
  `does not start with` means the image changed after
  1.6: run 1.6 again, set `SHA=` again, then 3.2 again.
* `FAILED` before `WRITING` → nothing was written. STOP.
* `WRITE INTERRUPTED` or `VERIFY FAILED` → do not unplug.
  Run the same command again. Fails again → Back to stock.

**3.3** Do not unplug yet. Go to section 4.

## 4. First boot (reads only)

**4.1 Do** (window 2):

```sh
tools/hw/bootlog.sh '/dev/cu.usbmodem*' ~/m80-first/boot1.log --image firmware/build-hw/m80fw.bin
```

Keep the single quotes.
**Expect:** `A USB console is on the bus already` …
`Unplug the keyboard now`.

**4.2 Do:** unplug the keyboard. Wait 5 seconds.
Hands off the screen. Plug it in.
**Expect:** window 2 says `Console appeared` and records.

**4.3 Watch the screen.**
**Expect:** the m80fw home screen within 30 seconds.
**If not:**

* `SAFE MODE` with `A finger was on the screen` although
  nobody touched it → tap `Start normally`. Next time it
  happens → STOP.
* `SAFE MODE` with `did not finish` → STOP.
* `SAFE MODE` with `M-Panel removed` → STOP.
* Dark screen → wait for 4.4.

**4.4** Window 2 finishes by itself (15–30 seconds after
plugging in).
**Expect:** `RESULT: SAFE TO CONTINUE.` and, if they were
caught, these lines:

* `build id: …-hw (start-up log)` — the same as in 1.6
* `reset reason: poweron`
* `safe-mode decision: none`
* `touch at start-up: no_finger, … ms` (about 1300 ms:
  the 1-second finger window; report the number) and, at
  the end of the same start-up line, `touch first report
  … ms` (how long the touch chip needs after its reset,
  expected 200 to 400 ms; report it)
* `USB at start-up: power_on … -> untouched`
* `M-Panel contacts: early 0xDF, later 0xDF`
* `LCD ID: …` (any value; report it)
* `USB switch to the link port` and `link port: … MASS80
  Screen (m80fw)`

`??` lines are fine: the console opened too late to see
them. `NOTE` lines are fine; report them.
`restarts while recording` with `reset reason: usb` is
fine too: on some computers opening the console restarts
the chip once.
**If not:**

* `RESULT: STOP` → STOP. (`build id` STOP: a different
  build runs than the one you checked.)
* `WARN` lines → Go on; report them.
* Screen still dark after 2 minutes → Back to stock
  (start at 7.1 d).

**4.5 Do:** tap and swipe on the home screen.
**Expect:** it reacts.
**If not:** Go on (note it). Safe mode can still be
reached over the link (6A).

## 5. Link checks (no firmware is written)

**5.1 Do** (window 1; leave it running):

```sh
tools/hw/m80d-session.sh
```

**Expect:** a line starting `+ HOME=/tmp/m80-first/home`,
then within about 10 seconds a line with `linked` and
`fw=m80fw`.
It uses its own files in `/tmp/m80-first`, never your
normal m80d setup.
Then window 1 also prints the keyboard's own log, one
line each, marked `device` (first the lines from its
start, then new ones). That is expected. It is the
keyboard's full log: keep this window's text.
**If not:**

* `Another m80d is already running` → STOP.
* No `linked` after 30 seconds: in window 3 run
  `tools/hw/ctl.sh devices` → STOP, keep both outputs.

**5.2 Do** (window 3): `tools/hw/ctl.sh status`
**Expect:** the `link` line says `linked`; the `device`
line starts with `m80fw 0.4.0`.
**If not:** STOP.

**5.3 Do:** a clean start for the reading. In window 3:

```sh
tools/hw/firstboot-check.sh --replug --bootlog ~/m80-first/boot1.log
```

It starts recording the keyboard's log through m80d and
says `Unplug the keyboard now`. Unplug it. When it says
`Unplugged. Wait 5 seconds, then plug it in again`, wait
5 seconds and plug it in (hands off the screen).
Leave the keyboard alone for the minute it takes.
**Expect:** `RESULT: SAFE TO CONTINUE.` with

* `build id: …-hw` — the same as in 1.6
* `no restart between reads`
* `reset reason: poweron`
* `boot count: 1 at … s -> 0 at … s`
* `touch at start-up: no_finger` (about 1300 ms)
* `touch first report: … ms after its reset` (from
  dbg.safemode; report it) and `USB at start-up: power_on
  -> untouched`
* `device log over the link: … line(s): decision, …,
  confirmation`
* `confirmation line: boot confirmed (30 s healthy …)`
* `M-Panel contacts: early 0xDF, later 0xDF [sampled at
  30 s]`
* `M-Panel trigger armed: yes, stored id 0xDF`

These last lines are printed 30 s after the start, when
no console can show them any more; they come through
the link.
**If not:** `RESULT: STOP` → STOP. `WARN` → Go on; report.
`boot count` shows `??` with `Too early` → run the same
command again (the keyboard keeps running; that is fine).
`device log over the link: no lines` or `NOTE` → Go on;
report it (the M-Panel lines then come from boot1.log, and
`build id` may show `??`).
It never says `Unplug` but `Plug the keyboard in now` →
m80d was not linked: plug it in now; if it was plugged in
all along, STOP and keep the output.

**5.4 Do:** the screen after a restart. Window 2:

```sh
tools/hw/bootlog.sh '/dev/cu.usbmodem*' ~/m80-first/boot2.log --restart
```

(`--restart`: this recording follows a software restart;
it waits 30 s for the console and says if none came.)
Then window 3: `tools/hw/ctl.sh reboot`
**Expect:** the screen goes dark briefly and draws the
home screen again within 30 seconds. Window 2 says
`Console appeared` about 2 to 3 seconds after the
restart and records the restart's start-up lines until
the link port takes over again (new in 0.1.1: the
restart hands the connector back to the console first).
Its table: `console after the restart: appeared, …
line(s)`, `reset reason: sw` or `usb` (NOTE, expected),
`USB at start-up: released … -> released,
USB-Serial-JTAG attached … ms later` (about 1000; report
it), `USB layer that acted: a (the re-attach)` and
`M-Panel trigger armed: yes, stored id 0xDF`.
**If not:** the screen stays dark → STOP.
`armed: no` → Go on; report it.
`WARN  console after the restart: did not appear` → Go
on; report it: the console did not come back after a
restart (the safe-mode tests in 6 show whether safe mode
has it). `NOTE … appeared, 0 lines` means it did come back;
its start-up lines were printed before the Mac could open
it (the link forwards a copy).

**5.5 Do:** `tools/hw/ctl.sh get dbg.panel_sleep`
**Expect:** `dbg.panel_sleep = {"on":false}`
(display off = backlight only).
Then: `tools/hw/ctl.sh power override sleep`
**Expect:** the screen goes dark within a second.
Touch the screen: the same picture is back at once.
**If not:** an error about `power` → skip this step.
Picture garbled or missing after the touch → STOP.

**5.6 (WRITES one setting — only if told to.)**
If a table said `NEXT: … dbg.safemode_panel …`, run:

```sh
tools/hw/ctl.sh set dbg.safemode_panel '{"forget": true}'
```

**Expect:** `ok`. Report the table that asked for it.

## 6. Safe-mode tests: proving the way back

Safe mode puts the chip's USB console on the bus, so the
flashing tools can always reach the keyboard. After a
restart from m80fw it first takes the connector back from
the link port: the console is off the bus for about a
second, then appears. Test 6B proves this on your unit.
Do it before you rely on m80fw for anything.

### 6A. Safe mode on request

**Do** (window 2):

```sh
tools/hw/bootlog.sh '/dev/cu.usbmodem*' ~/m80-first/safeA.log --expect requested --max 25
```

Then window 3: `tools/hw/ctl.sh reboot --mode safe`
**Expect:**

* The screen: `SAFE MODE`, `Asked to start in safe mode`,
  buttons `Start normally` and `Flash mode`, and a grey
  line under `SAFE MODE`: `USB console: back on the cable
  after 1.0 s off, host connected`. Report that line as
  it reads after 10 seconds.
* Window 1 says the link was lost and keeps retrying.
  That is fine.
* Window 2, after 25 seconds: `safe-mode decision:
  requested` (OK), `safe mode: requested`, `USB at
  start-up: released … attached … ms later`, `USB layer
  that acted: a (the re-attach)` and `safe-mode USB line:`
  with the grey line's text.

**If not:**

* The keyboard starts normally → STOP.
* The grey line says `… no host yet`: wait 10 seconds.
  The screen goes dark for a moment and comes back with
  `USB console: on the cable after a full reset, …` (the
  fallback: one full restart). `… host connected` then →
  Go on, report it. Still `no host yet` → STOP.
* Window 2 says `RESULT: STOP` (no USB console) → STOP.
* `safe-mode decision` is `??` but the screen shows
  `SAFE MODE` → Go on (the log line was missed).
* No picture, but window 2 shows `safe mode` → go on to
  6B (use the no-button route there).

### 6B. The way back (the escape hatch)

The keyboard is in safe mode from 6A.
Wait until window 2 has printed its `RESULT` line.

**B1 Do** (window 3): `tools/hw/ports.sh`
**Expect:** a last line `PORT=…`. Type it again (as in
2.2); it is usually the same name as before.

**B2 Do:** tap `Flash mode` on the screen.
**Expect:** at once, without a restart, the screen
changes to `FLASH MODE`, `Ready to install firmware`,
with one button `Leave flash mode`. m80fw 0.2.0 changes
the screen only: the USB console stays on the bus (0.1.1
took it off for a second). Wait 3 seconds, then run
`tools/hw/ports.sh` again: it shows the USB console.

**B3 Do:** `tools/hw/info.sh $PORT`
**Expect:** `chip: ESP32-P4 v1.3` and
`installed app: m80fw 0.4.0, IDF v5.5.1, built …`.
The tool restarts the chip into download mode itself.
**This proves the way back works.**

**If not:**

* After B2 `ports.sh` shows no USB console: note it and
  run B3 anyway.
* The buttons do not react, or nothing changed: do B3
  without B2 (the keyboard is still in safe mode).
* After B2 the normal home screen came back: note it. Do
  6A's command again (`tools/hw/ctl.sh reboot --mode
  safe`) and run B3 while `SAFE MODE` shows.
* `info.sh` fails → STOP. Do not use m80fw. Leave it
  plugged in. Send everything.

When `info.sh` connects, the screen goes dark (or keeps a
frozen picture): the chip is in the ROM downloader and the
firmware no longer drives it. That is expected.

**B4 Do:** unplug, wait 5 seconds, plug in.
**Expect:** the home screen. Window 1 links again.

### 6C. Finger held at power-up

**Do** (window 2):

```sh
tools/hw/bootlog.sh '/dev/cu.usbmodem*' ~/m80-first/safeC.log --expect finger_held --max 25
```

Unplug. Plug in, then at once put one finger flat on the
middle of the screen and keep it there for 5 seconds.
Lift it. (A finger already resting on the glass before
the plug goes in is not seen on this unit: the touch chip
calibrates with it. m80fw 0.2.0 does not reset the touch
chip after a power-up and looks at once.)
**Expect:** `SAFE MODE`, `A finger was on the screen at
start-up` within about 4 seconds. Window 2:
`safe-mode decision: finger_held` and `touch at start-up:
held, … ms` (the 1.5 s hold), with `touch first report …
ms` and `, not reset` at the end of the same line, and a
`touch trace` row (report both). The grey line: `USB console:
on the cable, host connected`.
Then tap `Start normally` → the home screen.
(`??` lines in window 2 are fine while the screen shows
`SAFE MODE`. `RESULT: STOP` with no USB console → STOP.)
**If not:** the home screen came straight away. Look at
window 2's `touch at start-up` line:

* `no_controller` → a known possible limit: on this unit
  the finger hold cannot work. Use 6A's command for safe
  mode instead. Go on.
* `no_finger` or `not_ready` → Go on; report the whole
  line (`touch first report …` says when the chip
  started).
* anything else → Go on; report it.

### 6D. Straight to flash mode (optional)

**Do:** `tools/hw/ctl.sh reboot --mode bootloader`, then
`tools/hw/ports.sh` and `tools/hw/info.sh $PORT`.
**Expect:** after about 3 seconds the screen: `FLASH
MODE`, `Ready to install firmware`, `USB is in flashing
mode: the flashing tool can connect.` and the button
`Leave flash mode` (0.1.1: flash mode keeps the firmware
running with the console on the bus; the flashing tool
restarts the chip into download mode itself). `ports.sh`
shows the USB console; `info.sh` as in B3 (the screen goes
dark when it connects). Then unplug and plug in: the home
screen. (Before `info.sh`, `Leave flash mode` also
returns to the home screen.)

## 7. Getting back to stock (WRITES everything)

**7.1** Put the keyboard in download mode. Use the first
of these that fits:

* **a.** m80fw 0.1.1 or later runs and window 1 says
  linked: `tools/hw/ctl.sh reboot --mode bootloader` (the
  screen then says `FLASH MODE`, `Ready to install
  firmware`). With m80fw 0.1.0 this restarts it normally:
  use **f**.
* **b.** The safe-mode screen shows (m80fw 0.1.1 or
  later): nothing to tap (the restore tool restarts the
  chip itself). Tap `Flash mode` only if
  `tools/hw/ports.sh` shows no USB console.
* **c.** m80fw runs but there is no link: start with a
  finger held (6C) to get safe mode.
* **d.** Screen dark, or it keeps restarting: leave it
  plugged in for 2 minutes. After 3 failed starts m80fw
  enters safe mode by itself. Then `tools/hw/ports.sh`
  shows a USB console.
* **d2.** Still no USB console after those 2 minutes:
  unplug, and start with a finger held (6C). The safe-mode
  checks run before anything else at power-up, so this can
  work even when the firmware hangs later.
* **e.** The stock firmware runs: Settings → Enter Flash
  Mode → Confirm.
* **f.** Whatever the installed firmware does, and the
  route when none of **a**–**d** put a USB console on the
  bus (m80fw 0.1.0: `ctl.sh reboot --mode bootloader`
  restarts it normally and safe mode has no USB, the
  state this keyboard was in after the first flash).
  Catch the console the chip shows for about a second at
  every power-up:

  ```sh
  tools/hw/catch.sh
  ```

  Unplug and plug the keyboard in when it says so. The
  moment the ROM's USB console appears it resets the chip
  into the downloader, before m80fw takes the USB over,
  and leaves it there.
  **Expect:** `Caught it: the chip is in the ROM
  downloader` and a last line `PORT=…`. Go to 7.3 (the
  console is already on the bus; 7.2 just confirms it).
  **If not:**
  * `m80fw won the race` → nothing changed, the keyboard
    runs normally. Run it again (one unplug/plug-in per
    run; a direct USB port, no hub, helps — the console
    appeared behind a dock here, which adds delay). Losing
    the race is normal: f stays the route to try, as often
    as it takes.
  * `A USB console (303a:1001) is already on the bus` and
    a `PORT=` line → the console is there: go on with 7.2.
  * `More than one USB console` → unplug the other
    Espressif device; STOP until it is gone.
  * `never appeared` or the chip did not answer the sync
    → check the cable; try again. Three times so → 7.5.

  Proven once on this keyboard (m80fw 0.1.0, behind a
  dock): the reset went out 218 ms after the console
  appeared and the chip stayed in the downloader. It does
  not depend on the installed firmware, so it is the route
  to lean on; the race can still be lost on a given try.
  Report exactly what it printed.

**7.2 Do:** `tools/hw/ports.sh` and type its `PORT=` line
(2.2).

**7.3 Do (WRITES what differs from the backup):**

```sh
tools/hw/restore-stock.sh $PORT $BAK --yes-flash
```

**Expect** (several minutes): first one line per region,
`already identical, not rewritten` or `differs` (the
compare reads only); then `RESTORING n of 7 regions …`,
one line per region it writes, then `OK: all regions
restored and verified by read-back (n rewritten, …
already identical)`. After a failed app write only the
app slot differs: the bootloader and partition table are
left as they are.
**If not:**

* `REFUSED` → nothing was written. STOP.
* `FAILED` (no `RESTORING` line yet) → nothing was
  written. Run `tools/hw/ports.sh`, set `PORT=` again, run
  7.3 again. Fails again → STOP.
* `RESTORE INTERRUPTED` or `VERIFY FAILED` → do not unplug.
  Run the same command again until it says OK.

**7.4 Do:** unplug, plug in.
**Expect:** the stock screen (0.13.4) with your settings
as they were at the backup.

**7.5 If no route in 7.1 has given a USB console that
stays:** route f (`tools/hw/catch.sh`) is the way back
that does not depend on the installed firmware, and a lost
race is normal: try f again (`tools/hw/first-flash.sh
--restore`, CONTINUE, f), as often as it takes. Only if
catch.sh fails three times in a way that is not a lost race
(the console never appears at power-up, or the chip does
not answer the sync): STOP. Do not try anything else.
Keep it plugged in and keep what you saw.

## 8. What this session finds out

Hardware facts nobody has seen yet, and which observation
settles each one.

| Unknown | Settled by |
|---|---|
| Does unplugging power the screen module off completely? | 5.3: `reset reason: poweron` |
| Do the M-Panel contacts read right 20 ms after power-up? | 4.4: `M-Panel contacts`, early = later |
| What does this M-Panel read (0xDF expected)? | 4.4: the same line |
| Does the panel trigger arm at 30 s? | 5.3: `M-Panel trigger armed: yes` (through the link); 5.4: `armed: yes, stored id 0xDF` |
| How long after its reset does the touch chip give its first report? (0.1.0 read it once at 20 ms: no finger ever seen) | 4.4 / 6C: `touch first report … ms` at the end of the start-up line; 5.3: dbg.safemode `touch_ready_ms` |
| Does the display start after power-on (reset pin 27)? | 4.3, by eye |
| …and after a software restart? | 5.4, by eye |
| What ID does the real display report? | 4.4: `LCD ID` |
| Is the 9 s bootloader watchdog stopped? | 5.3: no restart, uptime past 40 s |
| Is the build that runs the build you checked? | 4.4 / 5.3: `build id` (OK = same as 1.6) |
| Does the keyboard's log come through the link? | 5.1: `device` lines in window 1; 5.3: `device log over the link` |
| Is the USB connector on PHY 0 (link port appears)? | 4.4: `link port`; 5.1 `linked` |
| How long until USB moves to the link port? | 4.4: `USB switch … after N s` |
| Does opening the console restart the chip on this Mac? | any bootlog: `restarts while recording` (reason usb) |
| Does the console come back after a software restart (the re-attach)? | 5.4: `console after the restart: appeared`, `USB at start-up: released … attached … ms later` |
| Does safe mode after `reboot --mode safe` have the console (re-attach, or the full-reset fallback)? | 6A: the grey line (`back on the cable after 1.0 s off` = the re-attach worked; `after a full reset` = the fallback was needed); 6B B1 |
| Does `Flash mode` re-attach the console without a restart? | 6B B2: the `FLASH MODE` screen at once, `ports.sh` shows the console |
| Does `reboot --mode bootloader` give a console the flashing tool can use? | 6D |
| Does safe mode keep the USB console reachable? | 6A + 6B |
| Is display-off backlight only, and does wake work? | 5.5 |

What the tools cannot show yet: INFO's `panel` and
`build` fields. m80d drops them, so the M-Panel facts and
the build id come from the keyboard's log instead: its
start (the console, bootlog) and, through the link, the
lines printed later, such as `M-Panel at confirmation` at
30 s (5.3 with `--replug`). On the console those later
lines are never visible on the hardware: by then USB has
moved to the link port.

# Part 2: updating m80fw

An m80fw is installed and runs (after the first flash:
0.1.0; after the first update: 0.1.1). This part flashes
the newer image (0.4.0, `firmware/CMakeLists.txt`; the
newest release, 0.3.0, goes on with Part 3) over it and
then proves, one by one, the ways back that 0.1.1 brought
and 0.2.0 and later keep. Section 0's rules still hold.
Steps are numbered U1.1 to U7.7.

> **Run on one keyboard only.** Part 2 and the guide's
> `--update` flow ran once on the owner's keyboard (m80fw
> 0.1.1, 2026-11-14); anything beyond that is not confirmed
> on hardware.

What is different from the first flash:

* **No backup is taken.** The stock backup from step 2.4
  (`~/m80-backup/stock-0.13.4.bin` and `.bin.json`) must
  be there; it is never overwritten. Without it, STOP:
  only the first flash can make one, and that needs the
  stock firmware running.
* **The way into download mode depends on the installed
  m80fw.** With 0.1.0 the only way is `tools/hw/catch.sh`
  at power-on (its `reboot --mode bootloader` restarts it
  normally, and its safe mode has no USB after a restart).
  With 0.1.1 or later it is `tools/hw/ctl.sh reboot --mode
  bootloader` (flash mode), and `catch.sh` when that gives
  no console.
* **Its own folder:** `~/m80-update-0.4.0/` (logs, state,
  report). `~/m80-first/` is never touched.

The guided way, one Terminal window, in the repository
folder:

```sh
tools/hw/first-flash.sh --update
```

It runs the numbered steps below as the first flash's
guide does (same gates, same STOP / CONTINUE, the same
`--status` and `--from-start`, with `--update`). Its
report is `~/m80-update-0.4.0/guide-report.txt`; it ends
with the routes proven on this keyboard and the numbers
the firmware lane asked for. Back to stock from here:
`tools/hw/first-flash.sh --update --restore` (section 7).

In the manual way, type these first (window 3):

```sh
IMG=firmware/build-hw/m80fw.bin
BAK=~/m80-backup/stock-0.13.4.bin
mkdir -p ~/m80-update-0.4.0
```

## U1. Before you start (nothing touches the keyboard)

**U1.1 Do:** the lines above. **Expect:** nothing.

**U1.2 Do:** `pgrep -lx m80d`
**Expect:** nothing printed. **If not:** STOP.

**U1.3 Do:** `.venv/bin/python -m esptool version`
**Expect:** a line starting `esptool v5.`
**If not:** STOP.

**U1.4 Do:** check that `host/target/release/m80d` and
`m80ctl` exist (build them as in 1.4 if not).

**U1.5 Do:** check that `firmware/build-hw/m80fw.bin`
exists (build it as in 1.5 if not).

**U1.6 Do:** `tools/hw/preflight.sh`
**Expect:** `project / version: m80fw 0.4.0`, `image
SHA-256: …`, `short form: …`, `build id: …-hw`, then
`PREFLIGHT: OK TO FLASH`. Type `SHA=` and the first 8
characters, as in 1.6.
**If not:** STOP.

**U1.7 Do:** check the backup: both
`~/m80-backup/stock-0.13.4.bin` and its `.json` are there
(the guide also checks the file's SHA-256 against the
`.json`).
**If not:** STOP. Do not flash. Keep the report.

## U2. Into download mode

**U2.1 Do** (window 1): `tools/hw/m80d-session.sh`, then
(window 3) `tools/hw/ctl.sh status`.
**Expect:** `linked` within 30 s, and a `device` line
`m80fw 0.1.0 …` (or later): the installed version.
**If not:** no link after 30 s → run
`tools/hw/ctl.sh devices` and look at the screen. The
stock screen → STOP: this is the first flash
(`tools/hw/first-flash.sh`). Anything else → Go on with
catch.sh in U2.2.

**U2.2 Do:** the route the installed version has.

* **0.1.0, or no link:** quit m80d (Ctrl-C in window 1),
  then `tools/hw/catch.sh` and follow its prompts (unplug,
  plug in). **Expect:** `Caught it: the chip is in the ROM
  downloader` and a last line `PORT=…`; type it.
  **If not:** `m80fw won the race` or `never appeared` →
  nothing changed; run it again (the guide asks, at most 5
  tries in all, then STOP).
* **0.1.1 or later:** `tools/hw/ctl.sh reboot --mode
  bootloader`. **Expect:** after about 3 seconds `FLASH
  MODE`, `Ready to install firmware`, the button `Leave
  flash mode`; then `tools/hw/ports.sh` lists the USB
  console; type its `PORT=` line. Quit m80d.
  **If not:** no USB console after 3 tries 5 s apart, or
  the home screen came back → note it (the designed route
  failed) and use catch.sh as above.

## U3. What is installed

**U3.1 Do:** `tools/hw/info.sh $PORT`
**Expect:** `chip: ESP32-P4 v1.3`, `flash: 8 MB`, both
security lines `disabled`, `installed app: m80fw 0.1.0, …`
(the installed version, with its build id).
**If not:**

* `installed app: smartKeyboard …` → STOP: the stock
  firmware runs; use the first flash.
* `REFUSED` / `FAILED` after the flash-mode route → note
  it; U2.2 again with catch.sh.
* `REFUSED` / `FAILED` after catch.sh → `ports.sh`, set
  `PORT=` again, `info.sh` once more. Again → STOP.

From now on the screen may stay dark or frozen.

## U4. The backup

**U4.1 Do:** compare `~/m80-backup/stock-0.13.4.bin.json`
with U3.1: the same MAC, flash id and chip revision.
**If not:** STOP. Do not flash. (Missing files → STOP, as
in U1.7.)

## U5. Flash (WRITES the app to the keyboard)

**U5.1** Do not unplug since U3.1. If you did: U2.1 and
U2.2 again.

**U5.2 Do (WRITES):**

```sh
tools/hw/flash-app.sh $PORT $IMG --backup $BAK --yes-flash --expect-sha256 $SHA
```

**Expect:** as in 3.2 (`image: m80fw 0.4.0 …`, `match
the backup`, `WRITING`, `OK: app written and verified by
read-back`).
**If not:** what this try did decides:

* It said `WRITING` and then `WRITE INTERRUPTED`, `VERIFY
  FAILED` or an error → do not unplug; run the same
  command once more. Fails again → the app slot is partly
  written: m80fw will not start, which is expected. An app
  write never touches the bootloader or the partition
  table, so the chip's ROM still shows its console at
  every power-up: unplug, plug in, and go back to U2.1 /
  U2.2 (catch.sh), then U3.1, U4.1 and the write again.
* `REFUSED` with `not listed by the USB enumeration` or
  `not the chip's USB console`, or `FAILED` before
  `WRITING` → nothing was written in this try; the port is
  not the console any more. Back to U2.1 / U2.2 as above.
* `REFUSED` for any other reason → nothing was written;
  STOP (a replug starts the installed m80fw again). If the
  image or the backup is the cause, fix it and begin again
  with `tools/hw/first-flash.sh --update --from-start`.
* Back to stock stays available:
  `tools/hw/first-flash.sh --update --restore`.

**U5.3** Do not unplug yet. Go to U6.

## U6. First start of the new image

As sections 4 and 5, in the update's folder.

**U6.1 Do** (window 2):

```sh
tools/hw/bootlog.sh '/dev/cu.usbmodem*' ~/m80-update-0.4.0/boot1.log --image firmware/build-hw/m80fw.bin
```

**Expect:** `A USB console is on the bus already` …
`Unplug the keyboard now`.

**U6.2 Do:** unplug, wait 5 seconds, hands off the
screen, plug in. **Expect:** `Console appeared`.

**U6.3** Watch the screen. **Expect:** the home screen
within 30 seconds. **If not:** as 4.3.

**U6.4** Window 2 finishes by itself.
**Expect:** `RESULT: SAFE TO CONTINUE.` with `build id`
the same as in U1.6, `reset reason: poweron`, `touch at
start-up: no_finger, … ms` (about 1300), `touch first
report: … ms after its reset` (within 600 ms; report it),
`USB at start-up: power_on … -> untouched` and `start-up
time: home screen … ms after the reset` (report it).
**If not:** as 4.4.

**U6.5 Do:** tap and swipe. **If not:** Go on; note it.

**U6.6 Do** (window 1): `tools/hw/m80d-session.sh`
**Expect:** `linked` and `fw=m80fw` within 10 seconds.
**If not:** as 5.1.

**U6.7 Do:** `tools/hw/ctl.sh status`
**Expect:** the `device` line starts with `m80fw 0.4.0`.
**If not:** STOP.

**U6.8 Do:**

```sh
tools/hw/firstboot-check.sh --replug --bootlog ~/m80-update-0.4.0/boot1.log
```

**Expect** and **If not:** as 5.3, with `touch first
report: … ms after its reset (dbg.safemode)` and `USB at
start-up: power_on -> untouched (dbg.safemode)`.

**U6.9 Do:** `tools/hw/ctl.sh get dbg.panel_sleep`, then
`tools/hw/ctl.sh power override sleep`, as 5.5.

**U6.10** Only if a table asked for it: 5.6
(`tools/hw/ctl.sh set dbg.safemode_panel '{"forget": true}'`).

## U7. Proving the fixes

One route at a time, in this order. Each starts from a
normal start with window 1 linked (U7.5 and U7.6 from a
replug), and each ends there again, so a working way back
is there at every moment; `catch.sh` needs nothing from
the firmware and stays the way back throughout. A route
that fails is noted with what was seen, and the next
step follows, unless the step says STOP. Never run
`info.sh` while window 2 still records (wait for its
`RESULT` line), and quit m80d (window 1) before `info.sh`;
start it again after the replug.

**U7.1 Do** (i), a plain restart. Window 2:

```sh
tools/hw/bootlog.sh '/dev/cu.usbmodem*' ~/m80-update-0.4.0/restart.log --restart
```

Then window 3: `tools/hw/ctl.sh reboot`
**Expect:** the home screen again within 30 seconds;
window 2: `Console appeared` 2 to 3 seconds after the
command, `console after the restart: appeared, … line(s)`,
`USB at start-up: released … attached … ms later`, `USB
layer that acted: a (the re-attach)`. Window 1 says `link
lost` and links again (the guide reads both times from
m80d's log; report them).
**If not:** the screen stays dark → STOP. `console after
the restart: did not appear` → note it; go on.
(`appeared, 0 lines` is a pass: the console came back,
its lines came before the port could be opened; the guide
takes the USB layer from the link's copy. Seen so on the
unit, 2026-11-14.)

**U7.2 Do** (ii), safe mode on request. Window 2:

```sh
tools/hw/bootlog.sh '/dev/cu.usbmodem*' ~/m80-update-0.4.0/safe.log --expect requested --max 25 --restart
```

Then `tools/hw/ctl.sh reboot --mode safe`.
**Expect:** `SAFE MODE`, `Asked to start in safe mode`,
both buttons, and the grey USB line after 10 seconds: one
of the firmware's lines, expected `USB console: back on the
cable after 1.0 s off, host connected`. When window 2 has
its `RESULT` line: `tools/hw/ports.sh` lists the USB
console (about 2.5 s after the command). Then tap `Start
normally`: the home screen; window 1 links again.
**If not:**

* It starts normally → note it; go on.
* `… no host yet` → wait 10 seconds: `USB console: on the
  cable after a full reset, …` (the fallback) → note it.
* `ports.sh` lists no console → note it; tap `Start
  normally` (or unplug and plug in) and go on.
* `Start normally` does nothing → unplug and plug in; no
  home screen then → STOP.

(`info.sh` is not run here: it would leave the chip in
the downloader, and `Start normally` could not follow.
U7.3 and U7.4 run it.)

**U7.3 Do** (iii), flash mode by command. Window 2:

```sh
tools/hw/bootlog.sh '/dev/cu.usbmodem*' ~/m80-update-0.4.0/flash.log --expect requested --max 25 --restart
```

Then `tools/hw/ctl.sh reboot --mode bootloader`.
**Expect:** `FLASH MODE`, `Ready to install firmware`, the
button `Leave flash mode` (without the button if touch did
not start: note which). Window 2's table: `flash mode:
screen up with the 'Leave flash mode' button`. Then quit
m80d, `tools/hw/ports.sh` and `tools/hw/info.sh $PORT`:
`installed app: m80fw 0.4.0`. The screen goes dark or
freezes when `info.sh` takes the chip: note which. Unplug,
plug in: the home screen; start m80d again.
**If not:** the home screen came at once (it restarted
normally) → note it; go on. No console, or `info.sh`
fails → note it; unplug, plug in, go on.

**U7.4 Do** (iv), the safe-mode screen's Flash mode
button. Window 2:

```sh
tools/hw/bootlog.sh '/dev/cu.usbmodem*' ~/m80-update-0.4.0/button.log --expect requested --max 120 --restart
```

Then `tools/hw/ctl.sh reboot --mode safe`; when `SAFE
MODE` shows, tap `Flash mode`.
**Expect:** at once, without a restart, `FLASH MODE`,
`Ready to install firmware`; nothing else changes (m80fw
0.2.0: the screen only, the console stays on the bus).
Wait 3 seconds, stop window 2 (Ctrl-C): `Flash mode
button: the flash-mode screen; console unchanged (a host
has it)`. Quit m80d, `tools/hw/ports.sh`,
`tools/hw/info.sh $PORT` as in U7.3. Unplug, plug in: the
home screen.
**If not:**

* `FLASH MODE`, then a few seconds later it restarts into
  `SAFE MODE` (window 2: `reset reason: wdt`, NOTE, and
  `USB at start-up: … after a full reset (layer b)`): what
  0.1.1 did on the unit (2026-11-14); 0.2.0 should not.
  Note it (the button's route FAILED); run `ports.sh` and
  `info.sh` from that safe mode anyway, then unplug and
  plug in (or tap `Start normally`), and go on to U7.5.
* Nothing changed or the buttons do not react → note it;
  run `ports.sh` and `info.sh` anyway (the keyboard is
  still in safe mode). `info.sh` fails → note it.

**U7.5 Do** (v), a finger held at plug-in. Window 2:

```sh
tools/hw/bootlog.sh '/dev/cu.usbmodem*' ~/m80-update-0.4.0/finger.log --expect finger_held --max 25
```

Unplug. Plug in, then at once put one finger flat on the
middle of the screen; keep it there 5 seconds, lift it.
(A finger already resting on the glass before the plug
goes in is not seen on this unit.)
**Expect:** `SAFE MODE`, `A finger was on the screen at
start-up`, the grey line `USB console: on the cable, host
connected`. Window 2: `safe-mode decision: finger_held`,
`touch at start-up: held, … ms (…; first report … ms, not
reset; finger … ms, held … ms)`, `touch first report` and
`touch trace` (report them). Then quit m80d, `tools/hw/ports.sh`,
`tools/hw/info.sh $PORT` as in U7.3. (No replug: U7.6
does it.)
**If not:** the home screen came straight away → note
the `touch at start-up` line (`not_ready`,
`no_controller`, `no_finger`); go on.

**U7.6 Do** (vi), a normal power-on. Window 2:

```sh
tools/hw/bootlog.sh '/dev/cu.usbmodem*' ~/m80-update-0.4.0/power-on.log --image firmware/build-hw/m80fw.bin
```

Unplug, wait 5 seconds, hands off the screen, plug in.
**Expect:** the home screen; window 2: `start-up time:
home screen … ms after the reset; touch check … ms;
console on the bus … s`. Report it. (m80fw 0.1.0 on this
keyboard: home at 2012 ms, touch check 20 ms, console on
the bus 1.10 s; 0.1.1's finger window adds about a
second.) Window 1 links again.
**If not:** as 4.3.

**U7.7 Do** (vii), a finger held on the home screen
(m80fw 0.2.0). Window 3: `tools/hw/ctl.sh reboot`. As soon
as the home screen is back, put one finger flat on the
middle of the screen and keep it still until the screen
changes (about 3 seconds); lift it.
**Expect:** `SAFE MODE`, `A finger was held on the home
screen`, `Start normally restarts; a finger left on the
screen is ignored.` The guide reads `home hold: a finger
held … ms on Home (down … ms after Home appeared …)` from
m80d's log. Tap `Start normally`: the home screen, and
window 1 links again.
**If not:** the home screen stays → note it (the finger
went down more than 10 seconds after the home screen
appeared, or moved, or the touch chip had not started yet
after the restart); go on.

## U8. What the update proves

| Route or number | Settled by |
|---|---|
| Does catch.sh catch the console at power-on (the route that needs nothing from the firmware)? | U2.2: `Caught it` (with 0.1.0 installed it is the only route) |
| Does `reboot --mode bootloader` give flash mode, and does the flashing tool get in? | U7.3 (and U2.2 once 0.1.1 is installed): the `FLASH MODE` screen, `ports.sh`, `info.sh` |
| Does the console come back after a plain `reboot`? | U7.1: `console after the restart: appeared` |
| Does `reboot --mode safe` give safe mode with the console, and does Start normally leave it? | U7.2: the grey line, `ports.sh`, the home screen after Start normally |
| Does the safe-mode screen's Flash mode button give flash mode in place (no restart, the console unchanged), and does the tool get in? | U7.4: the `FLASH MODE` screen at once, `ports.sh`, `info.sh` |
| Does a finger held at plug-in give safe mode, and does the tool get in? | U7.5: `A finger was on the screen at start-up`, `ports.sh`, `info.sh` |
| When does the touch chip give its first report after its reset? | U6.4, U7.5, U7.6: `touch first report … ms`; U6.8: dbg.safemode `touch_ready_ms` |
| How long is the finger held before safe mode starts? | U7.5: `touch at start-up: held, … ms` |
| How long after `reboot` does m80d say `link lost`? | U7.1-U7.4: m80d's log (the guide reads it) |
| Which USB layer acted (none, a: the re-attach, b: the full reset)? | U7.1-U7.3: `USB layer that acted` |
| How long does a start take now? | U6.4, U7.6: `start-up time` |
| Does a finger held still on the home screen give safe mode, and does Start normally leave it? | U7.7: `A finger was held on the home screen`, the home screen after Start normally |

# Part 3: updating later (the short way)

Once m80fw is on the keyboard and Part 2 has run once, a new
release does not need the proofs again. One command, in the
repository folder (the main checkout is fine; no build
folder, nothing to prepare):

```sh
scripts/update.sh
```

It lists the releases in `releases/firmware/` and proposes
the newest: press Enter for it, or type another version
from the list. `scripts/update.sh 0.1.1` picks one
directly; `scripts/update.sh --list` only lists them.

* The first time it says `Building the service tools
  (first time: a few minutes)` and builds them itself.
  Wait.
* It shows what is on the keyboard now and what it will
  install, and asks one question: `Install m80fw … now?
  [y/N]`.
* An older version than the one on the keyboard is
  allowed: it says so and asks one more `y` first (the
  keyboard's settings may return to their defaults).
* With m80fw 0.1.1 or later it puts the keyboard into
  flash mode by itself: nothing to do.
* With 0.1.0, or when flash mode gives no USB console, it
  says when to unplug the keyboard and plug it in (the
  catch). If it says `m80fw won the race`, press Enter and
  do it again.
* Do not unplug while it says `Writing`.
* After writing it restarts the keyboard. If the keyboard
  stays in flash mode, it says so a few seconds later
  (`m80fw … is written and checked, but the keyboard
  stayed in flash mode …`): unplug it, wait 5 seconds,
  plug it back in. It waits up to 5 minutes for that and
  says `The keyboard is back` when it sees it.

It ends with `UPDATED: m80fw … (build …)`, or one `STOP:`
line and what to do next. Logs: `~/m80-updates/`. The
store and how a release gets into it: `releases/README.md`.
`NOT CONFIRMED YET: m80fw … is written and checked, but
the keyboard did not come back within 5 minutes` is not a
failure of the write: unplug the keyboard, plug it back
in, and run the same command again. It should say `UP TO
DATE` (press Enter when it asks whether to write it
again). If the screen stays dark, keep the log folder.

Run on one keyboard only, through `scripts/update.sh`
(m80fw 0.2.0 to 0.4.0). Flash mode by command (no
unplugging) is proven on the unit: Part 2's U7.3 on
2026-11-14 (FLASH MODE, then `info.sh` read the chip).
If a console does not come, the script falls back to the
unplug / plug-in by itself.

From 0.1.1 to 0.2.0 it asks nothing more: 0.2.0 starts
with its start-up screen, then the home screen; the link
comes up as the start-up screen ends. To go back to 0.1.1:
`scripts/update.sh 0.1.1`.

**From a build folder** (a developer's fresh build that is
not a release yet): `tools/hw/update.sh` (or
`tools/hw/update.sh path/to/m80fw.bin`) does the same with
the image checked by preflight instead of by its manifest,
and asks `Flash? [y/N]`. For anything unexpected its STOP
points to Part 2, `tools/hw/first-flash.sh --update`.

Then, once, optionally: `tools/hw/prove.sh`. It asks you
to tap Enter flash mode in Settings (0.1.1 to 0.2.x:
Settings → About → Enter flash mode; 0.3.0 and later:
Settings → Keyboard → About → Enter flash mode; it names
the path of the version on the keyboard), to unplug and
plug in, to tap Flash mode and Leave flash mode in safe
mode, to put a finger on the screen just after plugging
in, and to hold a finger still on the home screen, and
records each result (`~/m80-updates/<time>/prove.json`).
It stops only if the keyboard is unhealthy.

## Files and tools

* `tools/hw/preflight.sh` — checks the built image (1.6).
* `tools/hw/ports.sh` — lists ports, marks the console.
* `tools/hw/info.sh`, `backup.sh`, `flash-app.sh`,
  `restore-stock.sh` — the esptool scripts.
* `tools/hw/bootlog.sh` — records the start-up log,
  read-only. `--parse LOG` judges a saved log again.
* `tools/hw/m80d-session.sh`, `ctl.sh`,
  `firstboot-check.sh` — the link checks
  (`--replug`: also records the keyboard's log).
* `tools/hw/catch.sh` — into download mode at power-on,
  whatever the firmware does (7.1 f, U2.2).
* `tools/hw/first-flash.sh` — the guide (`--update`:
  Part 2).
* `scripts/update.sh` — Part 3, the short update, from the
  release store (`releases/firmware/`).
* `tools/hw/update.sh` — Part 3, the same from a build
  folder.
* `tools/hw/prove.sh` — after the update to 0.2.0, the
  proofs worth doing once (optional; see Part 3).

Details: `tools/hw/README.md`.
