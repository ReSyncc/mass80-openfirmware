"""emu/linkbridge.py: an external host talks to the emulated firmware over TCP (127.0.0.1)."""
import socket, time
from m80fw_util import requires_fw, boot, m80link, CONTROL, HELLO, PING
from emu.linkbridge import LinkBridge

pytestmark = requires_fw

def test_tcp_bridge_hello_and_ping():
    kb = boot()
    bridge = LinkBridge(kb.m.uart1, port=0, log=False)       # ephemeral port
    cli = socket.create_connection(('127.0.0.1', bridge.port), timeout=5)
    cli.setblocking(False)
    try:
        df = m80link.Deframer()
        def exchange(chan, method, payload, seq):
            cli.sendall(m80link.encode(chan, m80link.REQ, seq, method, payload))
            t_end = time.time() + 30
            while time.time() < t_end:
                kb.run_ms(5)
                bridge.poll()
                try: data = cli.recv(65536)
                except BlockingIOError: continue
                for f in df.feed(data):
                    if f['seq'] == seq: return f
            raise TimeoutError('no reply over TCP')
        f = exchange(CONTROL, HELLO, {'proto': 1, 'host': 'tcp-test', 'host_ver': '0', 'max_frame': 4096}, 11)
        assert f['kind'] == m80link.RSP and f['payload']['fw'] == 'm80fw'
        f = exchange(CONTROL, PING, {'x': b'\x00\x01'}, 12)
        assert f['payload'] == {'x': b'\x00\x01'}
    finally:
        cli.close(); bridge.close()
