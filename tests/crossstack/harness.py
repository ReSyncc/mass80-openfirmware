"""Cross-stack harness: the real m80d service (Rust) against the real m80fw firmware running in the emulator.

    device = EmulatedDevice.boot()            # firmware in the emulator, UART1 bridged to tcp://127.0.0.1:<port>
    device.start()                            # background thread pumps the emulator at wall-clock pace
    svc = M80d(bins, workdir, device.port)    # m80d in a private config dir / socket, endpoint tcp://...
    svc.start(); svc.wait_linked()
    svc.ctl('get', 'dbg.time')                # observe the device through m80ctl -> IPC -> m80d -> link

Time: the emulator runs on virtual time, m80d on wall time. EmuPump keeps the two roughly in step: it runs the
machine in short virtual slices and sleeps whenever virtual time gets ahead of the wall clock (the idle firmware
runs 2-3x faster than real time on a laptop). If the emulator falls behind (a loaded machine: the gate has seen it
run at 0.16x real time, "max lag" in the diagnostics), the device is merely slower to answer, which only holds if
m80d's wall-clock request budget covers the slowest answer at that pace. The longest is the HELLO after a REBOOT:
~2.2 s of virtual boot. m80d's default budget (2 s x 3 attempts = 6 s) needs the emulator at >= 0.37x real time;
past that m80d drops the transport and reconnects, by design, and a test that asserts the transport was kept fails
under load only. The harness therefore runs m80d with `retries = 10` (11 attempts, 22 s: >= 0.1x real time); the
2 s per-attempt timeout is unchanged, so a lost reply is still retried after 2 s (and the IPC client's and m80ctl's
timeouts, 30 s, stay above that budget). The device's 15 s liveness window counts virtual time and is not affected.
Every wait in the tests is a bounded poll with diagnostics, never a fixed sleep that has to be "long enough"; the
scenarios' waits (`Stack.wait`) count their timeout in the device's virtual time (`EmulatedDevice.vclock`), since
what they wait for runs on the device's timers (the dock hides 10 s after boot, a DIM after `dim_after_s`, ...),
so a slow emulator stretches them in wall time instead of failing them (wall-time cap: 10 x the timeout).

Process spawning: polling goes through a persistent JSON-RPC connection to m80d's socket (IpcClient), not through
an m80ctl process per poll. This Python process holds several emulated machines, and fork()ing it repeatedly
(subprocess's default) holds the GIL long enough to starve the pump thread -- the emulator then falls seconds
behind wall time and stops answering m80d in time. m80ctl is still used for the explicit commands, spawned with
posix_spawn (close_fds=False; Python's own fds are non-inheritable anyway).

Thread safety: the emulator is single-threaded. The pump holds `device.lock` while it runs a slice or shuttles
bridge bytes; tests take the same lock (`with device.locked() as kb:`) to read machine state (LEDC duty, panel
frame, UART log) between slices. Link traffic from the tests always goes through m80d (the bridge owns UART1).

Isolation: m80d gets its own config file, socket, lock file, plugin store and HOME under a temp dir, a tcp://
endpoint (so the link never enumerates or opens a serial port) and a fixed POSIX TZ. Nothing outside the temp dir and
the emulator's in-memory flash is written; processes are killed and sockets removed on teardown.

Real devices: `m80d run` builds the firmware-update feature's real environment (`FwEnv::real()`), which switches the
m80-flash guard's real devices on for the process; such a service lists this computer's USB bus every 2 s while its
link is down once it has seen a keyboard (the fw feature's bus poll), and `fw.check` / `fw.start` would list and open
real ports. The binary has no switch for a test environment, so the harness takes the one way out `FwEnv::real()`
offers: its data directory (`<data dir>/fw`, under the private HOME) cannot be created -- a plain file is put there
first -- and it falls back to `FwEnv::inert` *before* it enables real devices (no ports, no flasher: `fw.start` is
refused `unavailable`, nothing is listed). `M80d.wait_linked` checks the service's log for both facts each start
(INERT_FW_LINE present, REAL_DEVICES_LINE absent) and fails the suite if that ever stops being true.

What plays on this computer and its sound: `[media]` and `[sound]` default to `source = "system"` (this Mac's now
playing, its real volume, mute and microphone). The generated config sets both to `"none"` unless `extra_config` brings
its own section, which may only choose `"none"` or `"fake"` (the file-driven fakes): `M80d` refuses any other source
before the process starts (the config as written, parsed), and `M80d.wait_linked` asks each started service which
sources it really runs (`media.get` / `sound.get` `capability.source`) and stops it unless both are `fake` or `none`.
"""
import atexit, contextlib, json, os, shutil, signal, socket, subprocess, sys, threading, time

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
if ROOT not in sys.path: sys.path.insert(0, ROOT)
from emu.harness import Mass80          # noqa: E402
from emu.linkbridge import LinkBridge   # noqa: E402

# M80_CROSSSTACK_FW=<file> runs another image (e.g. a copy pinned while firmware/build is being rebuilt)
FW = os.environ.get('M80_CROSSSTACK_FW') or os.path.join(ROOT, 'firmware', 'build', 'm80fw.bin')
HOST_DIR = os.path.join(ROOT, 'host')

# m80d runs with this POSIX rule in $TZ; the device must end up applying the very same rule (not just an offset).
HOST_TZ = 'CET-1CEST,M3.5.0,M10.5.0/3'
HOST_TZ_IANA = 'Europe/Berlin'           # same rules, for computing the expected wall clock in Python
HOST_NAME = 'crossstack-host'


class StackError(AssertionError):
    pass


# Set while the current thread holds an EmulatedDevice lock: the device cannot run then, so any request that
# needs an answer from it (IPC -> m80d -> device) would only time out. IpcClient refuses instead of hanging.
_holding = threading.local()


def wait_until(cond, timeout, what, diag=None, interval=0.25, clock=None):
    """Poll cond() until it returns a truthy value (returned) or timeout seconds pass (AssertionError with
    diagnostics). Exceptions from cond() count as "not yet" but the last one is reported.

    `clock` (seconds) is the clock `timeout` counts on: wall time by default; `Stack.wait` passes the emulated
    device's (EmulatedDevice.vclock), so a wait for something the device does on its own timers lasts that long in
    the device's time, however far a loaded machine makes the emulator fall behind wall time. A wall-time cap of
    10 x timeout (at least 120 s) still ends a wait on a stalled emulator."""
    wall0 = time.monotonic()
    clock = clock or time.monotonic
    t0 = clock()
    wall_cap = max(10 * timeout, 120)
    last_exc = None
    while True:
        try:
            v = cond()
            if v: return v
        except Exception as e:  # noqa: BLE001 - reported below
            last_exc = e
        if clock() - t0 >= timeout or time.monotonic() - wall0 >= wall_cap: break
        time.sleep(interval)
    wall = time.monotonic() - wall0
    msg = f'timed out after {timeout:.0f} s waiting for: {what}'
    if clock is not time.monotonic:
        msg += f' (device time; {wall:.0f} s wall)'
    if last_exc is not None: msg += f'\nlast error: {last_exc!r}'
    if diag is not None: msg += '\n' + diag()
    raise StackError(msg)


# ------------------------------------------------------------------------------------------------- emulator side

class _Bridge(LinkBridge):
    """LinkBridge that records its events instead of printing them."""
    def __init__(self, uart, port, events):
        self.events = events
        super().__init__(uart, port=port, log=False)
    def _say(self, msg):
        self.events.append(f'{time.strftime("%H:%M:%S")} bridge: {msg}')


class EmulatedDevice:
    """m80fw in the emulator with UART1 bridged to TCP, pumped by a background thread at wall-clock pace."""

    SLICE_NS = 5_000_000                 # run the guest 5 ms (virtual) between bridge polls

    def __init__(self, kb, port=0):
        self.kb = kb
        self.events = []
        self.lock = threading.RLock()
        self.bridge = _Bridge(kb.m.uart1, port, self.events)
        self.port = self.bridge.port
        self.fault = None
        self._stop = threading.Event()
        self._thread = None
        self.lag_max = 0.0               # worst observed (wall - virtual) lag, seconds
        self.vclock = 0.0                # virtual seconds pumped so far, across machine swaps and resets (Stack.wait)
        self.retired = []                # machines swapped out (kept for diagnostics)
        self._rebase = True              # re-anchor virtual time to the wall clock (start, machine swap)
        self._resets_seen = kb.m.reset_count
        self.uart_wrap = None            # f(uart) -> object with host_write/host_read between bridge and UART1 (a tap)
        self.post_poll = []              # callables run by the pump right after each bridge poll (lock held)
        self._cut_requested = False

    @staticmethod
    def boot_machine(flash_data=None):
        """Boot firmware/build/m80fw.bin without an SD image (hermetic: no shared build/sdcard.img)."""
        return Mass80(FW, sdcard='', flash_data=flash_data).boot()

    @classmethod
    def boot(cls, port=0, flash_data=None):
        return cls(cls.boot_machine(flash_data), port)

    # -- pump --------------------------------------------------------------------------------------
    def start(self):
        assert self._thread is None
        self._thread = threading.Thread(target=self._run, name='emu-pump', daemon=True)
        self._thread.start()
        return self

    def _run(self):
        wall0 = virt0 = 0
        while not self._stop.is_set():
            with self.lock:
                m = self.kb.m
                if self._rebase:
                    wall0, virt0, self._rebase = time.monotonic(), m.time_ns, False
                    self._next_sample = 0
                t_slice = m.time_ns
                target = t_slice + self.SLICE_NS
                try:
                    r = m.run(until=lambda: m.time_ns >= target)
                except Exception as e:  # noqa: BLE001
                    r = f'exception: {e!r}'
                self.vclock += max(0, m.time_ns - t_slice) / 1e9
                if r:
                    self.fault = r
                    self.events.append(f'{time.strftime("%H:%M:%S")} pump: firmware fault: {r}')
                    return
                try:
                    if m.reset_count != self._resets_seen:   # a chip reset (REBOOT, watchdog) rebuilt UART1 in place
                        self._resets_seen = m.reset_count
                        self.bridge.uart = self._wrapped(m.uart1)
                    self.bridge.poll()
                    if self._cut_requested:                  # (never inside poll: the bridge still uses conn there)
                        self._cut_requested = False
                        self.cut_connection()
                    for f in self.post_poll: f()
                except OSError as e:
                    self.events.append(f'{time.strftime("%H:%M:%S")} pump: bridge error {e!r}')
                virt = (m.time_ns - virt0) / 1e9
            wall = time.monotonic() - wall0
            ahead = virt - wall
            if ahead > 0:
                time.sleep(min(ahead, 0.02))
            else:
                self.lag_max = max(self.lag_max, -ahead)
            if wall >= self._next_sample:                      # lag history for diagnostics
                self._next_sample = wall + 5
                self.events.append(f'{time.strftime("%H:%M:%S")} pump: virtual {virt:.1f} s, wall {wall:.1f} s')

    def _wrapped(self, uart):
        return self.uart_wrap(uart) if self.uart_wrap else uart

    def set_uart_wrap(self, wrap):
        """Put wrap(uart) between the TCP bridge and UART1, now and after every chip reset (a WireTap)."""
        with self.lock:
            self.uart_wrap = wrap
            self.bridge.uart = self._wrapped(self.kb.m.uart1)

    def cut_connection(self):
        """Close the host's TCP connection (a cable pulled): m80d sees the link drop and reconnects to the same
        listener, which accepts it as a new client. The device only sees the bytes stop, then a new HELLO."""
        with self.lock:
            c = self.bridge.conn
            if c is not None:
                with contextlib.suppress(OSError): c.close()
                self.bridge.conn = None
                self.events.append(f'{time.strftime("%H:%M:%S")} pump: connection cut by the test')

    def request_cut(self):
        """cut_connection() from inside the pump (a WireTap callback): done right after the current bridge poll."""
        self._cut_requested = True

    def stop(self):
        self._stop.set()
        if self._thread is not None:
            self._thread.join(timeout=10)
            self._thread = None

    def close(self):
        self.stop()
        with contextlib.suppress(Exception):
            self.bridge.close()

    @contextlib.contextmanager
    def locked(self):
        """The machine, paused between slices. Do not talk to m80d inside this block (the device is paused)."""
        with self.lock:
            depth = getattr(_holding, 'depth', 0)
            _holding.depth = depth + 1
            try:
                yield self.kb
            finally:
                _holding.depth = depth

    def frame(self):
        """Copy of the panel's current frame (PIL image) or None."""
        with self.locked() as kb:
            img = kb.image()
            return img.copy() if img is not None else None

    # -- restarts ----------------------------------------------------------------------------------
    def swap_machine(self, kb):
        """Replace the running machine by another (freshly booted) one behind the SAME TCP connection: to the host
        this is a device that rebooted without the transport dropping (like the emulator; unlike USB)."""
        with self.lock:
            self.retired.append(self.kb)
            self.kb = kb
            self.bridge.uart = self._wrapped(kb.m.uart1)
            self._resets_seen = kb.m.reset_count
            self._rebase = True
            self.events.append(f'{time.strftime("%H:%M:%S")} pump: machine swapped (transport kept)')

    def replace_with_new_listener(self, kb):
        """Close the bridge (the host sees the connection drop) and serve a new machine on the same port."""
        with self.lock:
            self.bridge.close()
            self.events.append(f'{time.strftime("%H:%M:%S")} pump: bridge closed, new machine on port {self.port}')
            self.retired.append(self.kb)
            self.kb = kb
            self.bridge = _Bridge(self._wrapped(kb.m.uart1), self.port, self.events)
            self._resets_seen = kb.m.reset_count
            self._rebase = True

    # -- fault injection ---------------------------------------------------------------------------
    def inject_to_host(self, data):
        """Bytes on the TCP stream towards the host, between whatever the firmware is sending."""
        with self.lock:
            c = self.bridge.conn
            if c is None: raise StackError('no host connected to the bridge')
            c.setblocking(True); c.sendall(data); c.setblocking(False)

    def inject_to_device(self, data):
        """Bytes towards the firmware, as if they had arrived on the TCP stream."""
        with self.lock:
            self.kb.m.uart1.host_write(data)

    # -- observation -------------------------------------------------------------------------------
    def uart_lines(self, pattern=None):
        with self.lock:
            lines = list(self.kb.lines)
        return [l for l in lines if pattern is None or pattern in l]

    def diagnostics(self, n=30):
        with self.lock:
            lines = list(self.kb.lines[-n:])
            vt = self.kb.ms
        out = [f'--- emulator (virtual {vt / 1000:.1f} s, max lag {self.lag_max:.2f} s, fault {self.fault!r}) UART tail:']
        out += ['  ' + l for l in lines]
        out += ['--- bridge/pump events:'] + ['  ' + e for e in self.events[-20:]]
        return '\n'.join(out)


# ------------------------------------------------------------------------------------------------- host side

def cargo_available():
    return shutil.which('cargo') is not None


def build_host_binaries(timeout=1200):
    """cargo build m80d + m80ctl (debug). Returns {'m80d': path, 'm80ctl': path}."""
    r = subprocess.run(['cargo', 'build', '--quiet', '-p', 'm80d', '-p', 'm80ctl'], cwd=HOST_DIR,
                       capture_output=True, text=True, timeout=timeout)
    if r.returncode != 0:
        raise RuntimeError(f'cargo build failed:\n{r.stderr[-4000:]}')
    target = os.environ.get('CARGO_TARGET_DIR') or os.path.join(HOST_DIR, 'target')
    exe = '.exe' if os.name == 'nt' else ''
    bins = {n: os.path.join(target, 'debug', n + exe) for n in ('m80d', 'm80ctl')}
    for p in bins.values():
        if not os.path.exists(p): raise RuntimeError(f'{p} missing after cargo build')
    return bins


def short_tempdir(prefix='m80xs-'):
    """A private temp dir whose socket path fits sun_path (103 bytes on macOS)."""
    import tempfile
    d = tempfile.mkdtemp(prefix=prefix)
    if len(os.path.join(d, 'm80d.sock')) > 100:
        shutil.rmtree(d, ignore_errors=True)
        d = tempfile.mkdtemp(prefix=prefix, dir='/tmp')
    return d


class IpcClient:
    """Minimal JSON-RPC 2.0 client for m80d's socket (one JSON value per line; notifications are skipped)."""
    def __init__(self, path, timeout=30):     # > m80d's request budget (22 s, module docs)
        self.path, self.timeout, self.sock, self.buf, self.next_id = path, timeout, None, b'', 1

    def close(self):
        if self.sock is not None:
            with contextlib.suppress(OSError): self.sock.close()
        self.sock, self.buf = None, b''

    def call(self, method, params=None):
        if getattr(_holding, 'depth', 0):
            raise StackError(f'IPC {method} while holding the emulator lock: the device is paused, this would hang')
        for attempt in (1, 2):                   # reconnect once (m80d restarted since the last call)
            try:
                if self.sock is None:
                    self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
                    self.sock.settimeout(self.timeout)
                    self.sock.connect(self.path)
                rid, self.next_id = self.next_id, self.next_id + 1
                req = {'jsonrpc': '2.0', 'id': rid, 'method': method}
                if params is not None: req['params'] = params
                self.sock.sendall(json.dumps(req).encode() + b'\n')
                while True:
                    while b'\n' not in self.buf:
                        chunk = self.sock.recv(65536)
                        if not chunk: raise ConnectionError('m80d closed the IPC connection')
                        self.buf += chunk
                    line, self.buf = self.buf.split(b'\n', 1)
                    if not line.strip(): continue
                    msg = json.loads(line)
                    if msg.get('id') != rid: continue
                    if 'error' in msg: raise RuntimeError(f'{method}: {msg["error"]}')
                    return msg.get('result')
            except (OSError, ConnectionError):
                self.close()
                if attempt == 2: raise


_live = set()                             # m80d processes started by this interpreter

# m80d's log lines that tell which firmware-update environment the process has (module docs, "Real devices")
INERT_FW_LINE = 'fw: no data directory; firmware updates are unavailable in this service'
REAL_DEVICES_LINE = 'real USB devices enabled'
# the only media / sound sources a cross-stack m80d may run (module docs): never "system"
SAFE_SOURCES = ('none', 'fake')


def data_dir(home):
    """m80d's data directory (`m80_ipc::paths::data_dir`, the `directories` crate's ProjectDirs dev.m80.m80d) for a
    process whose HOME is `home` and whose XDG_DATA_HOME is `home/.local/share` (M80d.env)."""
    if sys.platform == 'darwin':
        return os.path.join(home, 'Library', 'Application Support', 'dev.m80.m80d')
    return os.path.join(home, '.local', 'share', 'm80d')


@atexit.register
def _kill_leftovers():
    for p in list(_live):
        with contextlib.suppress(Exception):
            p.kill(); p.wait(timeout=5)


class M80d:
    """One m80d process in a private directory, driven through m80ctl and polled over its IPC socket.

    m80d stays in pytest's process group, so Ctrl-C or killing the group stops it too; an atexit hook kills any
    survivor when the interpreter exits normally."""

    def __init__(self, bins, workdir, port, keepalive_secs=3, host_name=HOST_NAME, extra_config=''):
        """`extra_config`: TOML appended to the generated config.toml (e.g. a `[deck]` or `[imaging]` table)."""
        self.bins = bins
        self.dir = workdir
        self.port = port
        self.config = os.path.join(workdir, 'config.toml')
        self.socket = os.path.join(workdir, 'm80d.sock')
        self.lock = os.path.join(workdir, 'm80d.lock')
        self.home = os.path.join(workdir, 'home')
        self.log_path = os.path.join(workdir, 'm80d.log')
        self.proc = None
        self.starts = 0
        self._checked_start = 0
        self.ipc = IpcClient(self.socket)
        os.makedirs(self.home, exist_ok=True)
        # the inert firmware-update environment (module docs, "Real devices"): <data dir>/fw cannot be a directory
        blocker = os.path.join(data_dir(self.home), 'fw')
        os.makedirs(os.path.dirname(blocker), exist_ok=True)
        if not os.path.exists(blocker):
            with open(blocker, 'w') as f:
                f.write('cross-stack harness: keeps m80d on FwEnv::inert (no real USB devices)\n')
        if not os.path.exists(self.config):
            with open(self.config, 'w') as f:
                f.write('# cross-stack test config (m80d appends host_id on first start)\n'
                        '[link]\n'
                        f'endpoint = "tcp://127.0.0.1:{port}"\n'
                        f'keepalive_secs = {keepalive_secs}\n'
                        'retries = 10\n'            # a slow emulator still answers within the budget (module docs)
                        f'host_name = "{host_name}"\n'
                        '\n[stats]\n'
                        'temperatures = false\n'
                        '\n[power]\n'
                        'idle_source = "none"\n'    # never let this machine's real idle state drive the test device
                        + ('' if '[media]' in extra_config else
                           '\n[media]\nsource = "none"\n')   # never read what really plays on this machine
                        + ('' if '[sound]' in extra_config else
                           '\n[sound]\nsource = "none"\n')   # never read or set this machine's real sound
                        + (
                        '\n[plugins]\n'
                        f'store_dir = "{os.path.join(workdir, "plugins")}"\n')
                        + (f'\n{extra_config.strip()}\n' if extra_config.strip() else ''))
        self._checked_sources = 0
        self.check_config_sources()

    def check_config_sources(self):
        """The config as written chooses only the `none` or `fake` media and sound sources (module docs)."""
        import tomllib
        with open(self.config, 'rb') as f:
            cfg = tomllib.load(f)
        bad = {s: cfg.get(s, {}).get('source', 'system') for s in ('media', 'sound')}
        bad = {s: v for s, v in bad.items() if v not in SAFE_SOURCES}
        if bad:
            raise StackError(f'{self.config}: a cross-stack m80d may only use the none or fake media / sound '
                             f'sources, not {bad} (harness module docs)')

    def check_fake_or_no_sources(self):
        """The running process reads neither this computer's now playing nor its sound (module docs): media.get and
        sound.get name the source each runs. Checked once per start."""
        if self._checked_sources == self.starts:
            return
        got = {s: self.ipc.call(f'{s}.get')['capability']['source'] for s in ('media', 'sound')}
        if any(v not in SAFE_SOURCES for v in got.values()):
            self.kill()
            raise StackError(f'the cross-stack m80d runs the sources {got}: only fake or none are allowed '
                             '(harness module docs); stopped it')
        self._checked_sources = self.starts

    def env(self):
        e = {k: v for k, v in os.environ.items() if not k.startswith('M80D_') and k not in ('TZ', 'RUST_LOG')}
        e.update(HOME=self.home, XDG_CONFIG_HOME=os.path.join(self.home, '.config'),
                 XDG_DATA_HOME=os.path.join(self.home, '.local', 'share'),
                 XDG_RUNTIME_DIR=self.dir, TZ=HOST_TZ, M80D_SOCKET=self.socket, M80D_CONFIG=self.config)
        return e

    def start(self):
        assert self.proc is None or self.proc.poll() is not None
        self.starts += 1
        log = open(self.log_path, 'a')
        log.write(f'\n===== m80d start #{self.starts} =====\n'); log.flush()
        self.proc = subprocess.Popen(
            [self.bins['m80d'], '--config', self.config, '--log', 'info,m80_link=debug', 'run',
             '--endpoint', f'tcp://127.0.0.1:{self.port}', '--socket', self.socket, '--lock-file', self.lock],
            stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT, env=self.env())
        log.close()
        _live.add(self.proc)
        return self

    def kill(self, sig=signal.SIGKILL):
        self.ipc.close()
        if self.proc is not None and self.proc.poll() is None:
            self.proc.send_signal(sig)
            try:
                self.proc.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self.proc.kill(); self.proc.wait(timeout=10)
        _live.discard(self.proc)

    def stop(self):
        """Graceful SIGTERM, escalating to SIGKILL."""
        self.kill(signal.SIGTERM)

    def alive(self):
        return self.proc is not None and self.proc.poll() is None

    # -- IPC via m80ctl ------------------------------------------------------------------------------
    def ctl(self, *args, timeout=30):
        """Run `m80ctl --json ARGS`; returns parsed JSON, or the plain text for commands without a JSON result."""
        r = subprocess.run([self.bins['m80ctl'], '--socket', self.socket, '--json', *args], capture_output=True,
                           text=True, timeout=timeout, env=self.env(), close_fds=False)  # posix_spawn, not fork
        if r.returncode != 0:
            raise RuntimeError(f'm80ctl {" ".join(args)} failed ({r.returncode}): {r.stderr.strip() or r.stdout.strip()}')
        out = r.stdout.strip()
        try:
            return json.loads(out) if out else None
        except ValueError:
            return out

    def status(self):
        return self.ipc.call('status')

    def get(self, key):
        """control.GET on the device, through m80d (settings.get)."""
        return self.ipc.call('settings.get', {'key': key})['value']

    def link(self):
        return self.status()['link']

    def log_tail(self, n=40):
        try:
            with open(self.log_path, errors='replace') as f:
                return f.readlines()[-n:]
        except OSError:
            return []

    def diagnostics(self):
        out = [f'--- m80d (alive={self.alive()}, rc={None if self.proc is None else self.proc.poll()}) log tail:']
        out += ['  ' + l.rstrip() for l in self.log_tail()]
        try:
            out.append('--- m80ctl status: ' + json.dumps(self.status()['link']))
        except Exception as e:  # noqa: BLE001
            out.append(f'--- m80ctl status unavailable: {e}')
        return '\n'.join(out)

    def wait_linked(self, timeout, min_generation=1, diag=None):
        """Wait until m80d reports `linked` with generation >= min_generation; returns link status. The first time
        after each start it also checks that this process has the inert firmware-update environment."""
        def ok():
            if not self.alive(): raise StackError('m80d exited')
            l = self.link()
            return l if l['state'] == 'linked' and l['generation'] >= min_generation else None
        l = wait_until(ok, timeout, f'm80d linked (generation >= {min_generation})', diag or self.diagnostics)
        self.check_no_real_devices()
        self.check_fake_or_no_sources()
        return l

    def this_start_log(self):
        """The log lines of the current process (since its start marker)."""
        try:
            with open(self.log_path, errors='replace') as f:
                text = f.read()
        except OSError:
            return []
        return text.rsplit(f'===== m80d start #{self.starts} =====', 1)[-1].splitlines()

    def check_no_real_devices(self):
        """The running process built FwEnv::inert, not FwEnv::real (module docs, "Real devices"): its log has
        INERT_FW_LINE and no REAL_DEVICES_LINE. Checked once per start (both are logged before the service starts,
        so before the link exists)."""
        if self._checked_start == self.starts:
            return
        lines = self.this_start_log()
        real = [l for l in lines if REAL_DEVICES_LINE in l]
        if real or not any(INERT_FW_LINE in l for l in lines):
            self.kill()
            raise StackError('the cross-stack m80d did not get the inert firmware-update environment '
                             f'(real devices: {real!r}; the fallback line {INERT_FW_LINE!r} '
                             f'{"absent" if not any(INERT_FW_LINE in l for l in lines) else "present"}): the '
                             "harness's guard no longer works (harness module docs, \"Real devices\"); stopped it")
        self._checked_start = self.starts


def free_port():
    s = socket.socket(); s.bind(('127.0.0.1', 0)); p = s.getsockname()[1]; s.close()
    return p


# ------------------------------------------------------------------------------------- checks shared by scenarios
# Used by more than one tests/crossstack/test_<feature>.py file; feature-specific helpers stay in their own file.
import datetime, re  # noqa: E402

FW_CAPS = ['deck', 'files', 'media', 'power', 'profile', 'sound', 'stats']   # compared as a set: registration order is a link-order
#                                                             detail ("deck": deck-fw's channel 5, the 0.3.0 line)

# The device owns its display power (docs/contracts/power): with no host idle source it dims after 120 s and turns
# off after 300 s on its own timers, shifts the whole UI by up to 3 px every minute, auto-hides the dock 10 s after
# the last touch and forces an ambient overlay after 10 min of static content. The session therefore runs with this
# policy (pushed through m80d, persisted in its config, re-pushed after every HELLO) plus an `awake` override held
# through m80d: a lit, still panel whose frames change only when content does. Tests that change either restore it.
SESSION_POLICY = {'dim_after_s': 86400, 'off_after_s': 86400, 'pixel_shift': False, 'static_limit_s': 86400}


def backlight_duty(percent):
    """LEDC duty for a backlight level, exactly as the firmware's brightness arbiter computes it (board_backlight.c:
    13-bit PWM, duty = (8191 * min(user level, power limit) + 50) / 100)."""
    return (8191 * percent + 50) // 100


def lit_and_still(svc):
    """dbg.power if the device shows the session's display state (ON, power limit 100 so the duty is the user's
    level, panel awake and rendering, no overlay, UI centred, dock already auto-hidden), else None."""
    p = svc.get('dbg.power')
    ok = (p['state'], p['limit'], p['panel_awake'], p['paused'], p['ambient'], p['refreshing'], p['offset_x'],
          p['offset_y'], p['chrome_hidden']) == ('on', 100, True, False, False, False, 0, 0, True)
    return p if ok else None


def now_ms():
    return int(time.time() * 1000)


def config_host_id(stack):
    m = re.search(r'^host_id = "([0-9a-f]{32})"', open(stack.m80d.config).read(), re.M)
    return m and m.group(1)


def expected_clock(unix_ms):
    try:
        from zoneinfo import ZoneInfo
        tz = ZoneInfo(HOST_TZ_IANA)
    except Exception:  # noqa: BLE001 - no tz database: skip the wall-clock comparison
        return None
    return datetime.datetime.fromtimestamp(unix_ms / 1000, tz).strftime('%H:%M')


def check_time(stack, dev_desc):
    """The device clock was set from the host: valid, within tolerance of our wall clock, POSIX rule applied."""
    d = stack.m80d
    t = stack.wait(lambda: (lambda v: v if v['valid'] else None)(d.get('dbg.time')), f'{dev_desc}: time valid')
    tol_ms = 3000 + 2000 * stack.device.lag_max
    assert abs(t['unix_ms'] - now_ms()) < tol_ms, (t, now_ms(), stack.diagnostics())
    assert t['tz'] == HOST_TZ, f'device applies the host POSIX rule, not a fixed offset: {t}'
    seen = []
    def clock_matches():                     # the UI refreshes every 250 ms; a minute may roll over meanwhile
        t = d.get('dbg.time')
        want, shown = expected_clock(t['unix_ms']), d.get('dbg.clock')
        seen.append((shown, want))
        return want is None or shown == want
    wait_until(clock_matches, 30, f'{dev_desc}: rendered clock matches {HOST_TZ}',
               lambda: f'(shown, expected) last: {seen[-3:]}\n' + stack.diagnostics())


# ------------------------------------------------------------------------------------------------- wire and card
import cbor2, struct, subprocess as _sp  # noqa: E402
sys.path.insert(0, os.path.join(ROOT, 'tools'))
import m80link  # noqa: E402

CH_FILES, CH_DECK, CH_PROFILE = 2, 5, 7
WRITE_BEGIN, WRITE_CHUNK, WRITE_END = 3, 4, 5                    # docs/protocol/chan-2-files.md
P_STATE, P_BEGIN, P_COMMIT, P_ACTIVE, P_FORGET, P_LIST = 1, 2, 3, 4, 5, 6   # docs/contracts/profiles/channel.md


class _Splitter:
    """0x00-delimited frames out of a byte stream (bytes pass unchanged elsewhere); bytes.find, not a byte loop."""
    def __init__(self):
        self.buf = bytearray()

    def feed(self, data):
        self.buf += data
        out = []
        while (i := self.buf.find(0)) >= 0:
            wire = bytes(self.buf[:i])
            del self.buf[:i + 1]
            if wire:
                out.append(wire)
        return out


class WireTap:
    """Byte pipe between the TCP bridge and the firmware's UART1 (EmulatedDevice.set_uart_wrap) that records the
    frames of channels 2 (files) and 7 (profile) both ways (TapLog.chans: more can be added, e.g. 5 for the deck) --
    what the service sent and what the device answered -- without changing a byte, and can drop one device->host
    reply (a lost frame). Lock held (pump thread).

    log: (i, dir, chan, kind, seq, method, summary) with dir 'h2d' / 'd2h'; summary: the decoded payload for chan 7
    and for WRITE_BEGIN / WRITE_END and their replies, (off, len) for WRITE_CHUNK, None for its reply."""

    def __init__(self, uart, shared):
        self.uart, self.shared = uart, shared          # shared: one TapLog across chip resets
        self.rx, self.tx = _Splitter(), _Splitter()

    def _note(self, d, wire):
        try:
            f = m80link.decode(wire)
        except Exception:  # noqa: BLE001 - not ours to judge: the firmware / m80d count bad frames
            return True
        sh = self.shared
        if f['chan'] == 0 and f['method'] == 1 and f['kind'] == m80link.REQ and d == 'h2d':
            sh.session += 1                              # a HELLO: the service's seq numbers start over
        if f['chan'] not in sh.chans:
            return True
        p = f['payload']
        if f['chan'] == CH_FILES and f['method'] == WRITE_CHUNK:
            summ = (p.get('off'), len(p.get('data', b''))) if d == 'h2d' and isinstance(p, dict) else (
                p if f['kind'] == m80link.ERR else None)
        else:
            summ = p
        if d == 'd2h' and sh.drop is not None and sh.drop(f):
            sh.dropped.append((f['chan'], f['kind'], f['seq'], f['method'], summ))
            sh.drop = None
            return False
        sh.log.append((len(sh.log), d, f['chan'], f['kind'], f['seq'], f['method'], summ, sh.session))
        if sh.on_frame is not None:
            sh.on_frame(d, f)
        return True

    def host_write(self, data):                          # host -> device: observe
        for w in self.tx.feed(data):
            self._note('h2d', w)
        self.uart.host_write(data)

    def host_read(self):                                 # device -> host: observe, maybe drop one frame
        """Whole frames only go on (a partial one waits for its end, at most one bridge poll): a dropped frame
        leaves the stream intact (0x00-delimited COBS, docs/protocol/README.md)."""
        data = self.uart.host_read()
        if not data:
            return data
        self.rx.buf += data
        out = bytearray()
        while (i := self.rx.buf.find(0)) >= 0:
            wire = bytes(self.rx.buf[:i])
            del self.rx.buf[:i + 1]
            if not wire or self._note('d2h', wire):
                out += wire + b'\x00'
        return bytes(out)


class TapLog:
    """What a WireTap saw (shared across chip resets). log entries: (i, dir, chan, kind, seq, method, summary,
    session) -- session counts the service's HELLOs, so (session, seq) names one request."""
    def __init__(self, chans=(2, 7)):
        self.chans = set(chans)                          # the channels recorded (files and profile by default)
        self.log, self.dropped = [], []
        self.session = 0
        self.drop = None                                 # f(frame) -> True to drop that device->host frame (once)
        self.on_frame = None                             # f(dir, frame), pump thread

    def mark(self):
        return len(self.log)

    def since(self, mark, d=None, chan=None, kind=None, method=None):
        return [e for e in self.log[mark:] if (d is None or e[1] == d) and (chan is None or e[2] == chan)
                and (kind is None or e[3] == kind) and (method is None or e[5] == method)]

    def requests(self, mark, chan, method=None, retries=False):
        """The service's requests on `chan` (host->device REQ) since mark; a link-level retry (the same request
        again: same session and seq, after a lost or late reply) counts once unless retries=True."""
        out, seen = [], set()
        for e in self.since(mark, 'h2d', chan, m80link.REQ, method):
            key = (e[7], e[2], e[4])
            if retries or key not in seen:
                out.append(e)
                seen.add(key)
        return out

    def uploads(self, mark):
        """Paths of the files the service started uploading since mark (WRITE_BEGIN requests)."""
        return [e[6]['path'] for e in self.requests(mark, CH_FILES, WRITE_BEGIN)]

    def actives(self, mark):
        """The device's ACTIVE EVTs since mark: [(source, host_id, rev)]."""
        return [(e[6]['source'], e[6]['host_id'], e[6]['rev'])
                for e in self.since(mark, 'd2h', CH_PROFILE, m80link.EVT, P_ACTIVE)]


def make_card_image(dirpath, files=None, size_mb=40):
    """An SD image made by tools/mksdcard.py from {path: bytes} (persistent: the emulator writes through to it)."""
    src = os.path.join(dirpath, 'card-src')
    os.makedirs(src, exist_ok=True)
    for path, data in (files or {}).items():
        full = os.path.join(src, *path.strip('/').split('/'))
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, 'wb') as f:
            f.write(data)
    img = os.path.join(dirpath, 'sd.img')
    _sp.run([sys.executable, '-W', 'ignore', os.path.join(ROOT, 'tools', 'mksdcard.py'), src, img, str(size_mb)],
            check=True, capture_output=True)
    return img


THEME_FIX = os.path.join(ROOT, 'docs', 'contracts', 'theme', 'fixtures')
WALLPAPER_DIR = '/cache/wallpapers'                                  # docs/contracts/imaging "Steps" (name)
WALLPAPER_BYTES = 460_812                                            # 480 x 480 fmt 0 (theme "Image files")


def theme_section(theme_id, wp=(), rotate_s=0):
    """theme.cbor as the service writes it: the theme fixture's section_<id>.json, plus the imaging contract's keys
    ("The theme section keys": `wp` the device files' SHA-256 in rotation order when there is one, `wp_rotate_s` when
    it is not 0), canonical CBOR (the fixtures' own encoding: re-encoding the plain fixture gives its bytes)."""
    with open(os.path.join(THEME_FIX, f'section_{theme_id}.json')) as f:
        plain = bytes.fromhex(json.load(f)['cbor_hex'])
    if not wp:
        return plain
    m = cbor2.loads(plain)
    m['wp'] = [bytes.fromhex(h) for h in wp]
    if rotate_s:
        m['wp_rotate_s'] = rotate_s
    return cbor2.dumps(m, canonical=True)


def effective_wallpapers(svc):
    """The SHA-256 hex of each wallpaper the service's active slot puts into `wp` (imaging.get: missing files are
    left out), and the rotation interval."""
    w = svc.ipc.call('imaging.get')
    return [x['sha256'] for x in w['wallpapers'] if not x.get('missing')], w['rotate_s']


def wallpaper_path(sha_hex):
    return f'{WALLPAPER_DIR}/{sha_hex}'


def m80i_words(data):
    """A fmt 0 image file (theme "Image files": "M80I", w, h u16 LE, fmt, 3 zero bytes, RGB565 LE words) as an
    (h, w) numpy array of words."""
    import numpy as np
    assert data[:4] == b'M80I' and data[8] == 0, data[:12]
    w, h = struct.unpack_from('<HH', data, 4)
    assert len(data) == 12 + 2 * w * h, (w, h, len(data))
    return np.frombuffer(data[12:], dtype='<u2').reshape(h, w)


def frame_words(kb):
    """The panel's frame as a 480 x 480 array of RGB565 words (call with the emulator lock held)."""
    import numpy as np
    return np.frombuffer(bytes(kb.m.panel.frame[:480 * 480 * 2]), dtype='<u2').reshape(480, 480).copy()


def wait_frame(cs, check, what, timeout=5, words=False):
    """The panel's frame shows something: check(frame) -> None when it does, else what is still wrong. The frame is the
    last one the firmware presented, a render after the state its dbg.* keys report, so a frame check waits for it
    (`timeout` in device time, through cs.wait). `frame`: a PIL image, or with words=True a 480 x 480 array of RGB565
    words (frame_words). Returns the frame that passed."""
    last = ['no frame yet']
    def ok():
        if words:
            with cs.device.locked() as kb:
                f = frame_words(kb) if kb.m.panel.frame else None
        else:
            f = cs.device.frame()
        if f is None:
            return None
        last[0] = check(f)
        return (f,) if last[0] is None else None          # (a tuple: an array has no truth value)
    try:
        return cs.wait(ok, f'the frame: {what}', timeout=timeout)[0]
    except StackError as e:
        raise StackError(f'{e}\nlast frame check: {last[0]}') from None


def toasts(device, since=0):
    """The toasts the keyboard showed (the settings-device seam logs each: "toast (<kind>): <text>") after UART line
    `since`: [(kind, text)]."""
    out = []
    for l in device.uart_lines()[since:]:
        m = re.search(r'toast \((\w+)\): (.*)$', l)
        if m:
            out.append((m.group(1), m.group(2)))
    return out


def device_ms(device):
    """The emulated machine's clock, ms (the firmware's own time; unlike `vclock` it also counts what a test runs
    inside `device.locked()`)."""
    return device.kb.ms


def run_for(device, ms, what='device time'):
    """Let the pump run the device for `ms` of its own time (nothing else happens meanwhile)."""
    t0 = device_ms(device)
    wait_until(lambda: device_ms(device) - t0 >= ms, ms / 1000 + 1, f'{ms} ms of {what}', device.diagnostics,
               interval=0.005, clock=lambda: device_ms(device) / 1000)       # (a stalled emulator: the wall cap)


def press(device, x, y):
    """A finger down (or moved) at x, y; the pump keeps running the device at wall-clock pace (the link answers on
    time), unlike `kb.tap`, which runs the machine inside the lock."""
    with device.locked() as kb:
        kb.m.touch.press(x, y)


def lift(device):
    """The finger up; returns the device time (ms) of the release (read while the device is paused)."""
    with device.locked() as kb:
        kb.m.touch.release()
        return kb.ms


def glide(device, points, timeout=60):
    """A finger played by the pump itself on the device's clock (EmulatedDevice.post_poll, every 5 ms of device time),
    so a gesture keeps its timing however the test thread is scheduled: `points` [(ms after the start, (x, y) or None
    for the release)], in time order, the last one a release. Returns (device ms of the first point, of the release)."""
    state = {'i': 0, 't0': None, 'times': []}
    done = threading.Event()

    def step():                                          # pump thread, lock held
        if done.is_set():
            return
        now = device.kb.ms
        if state['t0'] is None:
            state['t0'] = now
        while state['i'] < len(points) and points[state['i']][0] <= now - state['t0']:
            xy = points[state['i']][1]
            if xy is None:
                device.kb.m.touch.release()
            else:
                device.kb.m.touch.press(*xy)
            state['times'].append(now)
            state['i'] += 1
        if state['i'] == len(points):
            done.set()

    with device.lock:
        device.post_poll.append(step)
    try:
        if not done.wait(timeout):
            raise StackError(f'the gesture did not finish in {timeout} s: {state}\n' + device.diagnostics())
    finally:
        with device.lock:
            device.post_poll.remove(step)
            if not done.is_set():
                device.kb.m.touch.release()
    return state['times'][0], state['times'][-1]


def tap(device, x, y, hold_ms=80):
    """Press, hold `hold_ms` of device time, release, 60 ms more (as `kb.tap`, with the pump running). Returns the
    device time (ms) of the release."""
    press(device, x, y)
    run_for(device, hold_ms, 'a finger on the panel')
    t_up = lift(device)
    run_for(device, 60, 'the release read')
    return t_up


def read_card(img):
    """{lower-case path: bytes or None (directory)} of the image (pyfatfs, read-only). Pause the emulator around it
    (device.locked()): FatFs has flushed its caches once a request has been answered."""
    import warnings
    warnings.simplefilter('ignore')
    from pyfatfs.PyFatFS import PyFatFS
    out = {}
    with PyFatFS(img, read_only=True) as fs:
        for path, info in fs.walk.info():
            out[path.lower()] = None if info.is_dir else fs.readbytes(path)
    return out
