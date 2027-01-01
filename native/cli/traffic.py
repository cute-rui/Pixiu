"""Loopback-only test of a real Mihomo data path in the Linux CI job."""
import json
import os
import socket
import socketserver
import struct
import subprocess
import threading
import time
from pathlib import Path

IP = "127.0.0.1"
RUNTIME = Path(os.environ["XDG_CONFIG_HOME"]) / "pixiu-native"


def cli(*args, body=None):
    return subprocess.check_output(["pixiu", *args], input=body, text=True, timeout=35)


def request():
    return subprocess.check_output([
        "curl", "-fsS", "--max-time", "4", "--noproxy", "", "--proxy",
        "http://127.0.0.1:7890", "http://127.0.0.1:20104/probe"
    ])


def respond(connection, body):
    assert connection.rfile.readline().startswith(b"GET /probe ")
    while connection.rfile.readline() not in (b"\r\n", b""):
        pass
    connection.wfile.write(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: %d\r\n\r\n%s"
                           % (len(body), body))


class Direct(socketserver.StreamRequestHandler):
    def handle(self):
        respond(self, b"direct")


class LocalNode(socketserver.StreamRequestHandler):
    """Only acknowledge the fixture's exact destination. Never forward a socket."""
    def handle(self):
        version, count = self.rfile.read(2)
        assert version == 5 and 0 in self.rfile.read(count)
        self.wfile.write(b"\x05\x00")
        assert self.rfile.read(10) == b"\x05\x01\x00\x01" + socket.inet_aton(IP) + struct.pack("!H", 20104)
        self.wfile.write(b"\x05\x00\x00\x01" + socket.inet_aton(IP) + struct.pack("!H", 20102))
        respond(self, b"socks")


QUESTION = b"\x05pixiu\x04test\x00\x00\x01\x00\x01"
ADDRESS = socket.inet_aton("192.0.2.56")


class Resolver(socketserver.BaseRequestHandler):
    def handle(self):
        query, sock = self.request
        if query[12:12+len(QUESTION)].lower() != QUESTION:
            return
        answer = query[:2] + struct.pack("!5H", 0x8180, 1, 1, 0, 0)
        answer += query[12:12+len(QUESTION)] + struct.pack("!HHHIH", 0xc00c, 1, 1, 60, 4) + ADDRESS
        sock.sendto(answer, self.client_address)


def start(server):
    threading.Thread(target=server.serve_forever, daemon=True).start()


print("Verify DNS lookup and rule-based routing", flush=True)
start(socketserver.TCPServer((IP, 20102), LocalNode))
start(socketserver.TCPServer((IP, 20104), Direct))
start(socketserver.UDPServer((IP, 20105), Resolver))
cli("section", "dns", "--set", body="""enable: true
listen: 127.0.0.1:20106
enhanced-mode: redir-host
nameserver: ['udp://127.0.0.1:20105']
""")
with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as client:
    client.settimeout(3)
    for attempt in range(3):
        client.sendto(struct.pack("!6H", 101, 256, 1, 0, 0, 0) + QUESTION, (IP, 20106))
        try:
            reply = client.recv(4096)
            assert reply[:2] == b"\x00e" and ADDRESS in reply, "unexpected DNS answer"
            break
        except TimeoutError:
            if attempt == 2:
                raise
            time.sleep(0.3)

cli("select", "Pixiu", "Local")
assert request() == b"socks"
print("Verify a failed node probe reaches only that proxy and keeps the active exit",flush=True)
contacted=threading.Event()
class ProbeTarget(socketserver.StreamRequestHandler):
    def handle(self):
        if self.rfile.readline().startswith(b"CONNECT www.gstatic.com:443 "):
            contacted.set()
        self.wfile.write(b"HTTP/1.1 502 Bad Gateway\r\nConnection: close\r\n\r\n")

start(socketserver.TCPServer((IP,20103), ProbeTarget))
failed=subprocess.run(["pixiu","test-node","East"],timeout=15,capture_output=True)
assert contacted.is_set() and failed.returncode!=0
assert request()==b"socks"
cli("section", "rules", "--set", body='["IP-CIDR,127.0.0.1/32,DIRECT,no-resolve","MATCH,Pixiu"]')
assert request() == b"direct"
assert "20104" in cli("log")
print("Verify temporary debug session receives live traffic without profile edits", flush=True)
level=cli("section", "log-level")
with subprocess.Popen(["pixiu","debug","--seconds","5"], stdout=subprocess.PIPE, text=True) as process:
    for _ in range(5):
        time.sleep(0.6)
        assert request()==b"direct"
    report,_=process.communicate(timeout=12)
    assert process.returncode==0 and "[Mihomo]" in report and "20104" in report
    assert "[Pixiu] capture started" in report and "capture stopped" in report
assert cli("section", "log-level")==level
print("Verify refusal to stop a process with a mismatched identity", flush=True)
record = RUNTIME / "process.json"
original = record.read_bytes()
pid, start_time, exe = json.loads(original)
try:
    record.write_text(json.dumps([pid, start_time, exe + ".wrong"]))
    result = subprocess.run(["pixiu", "stop"], capture_output=True, text=True, timeout=15)
    assert result.returncode != 0 and "标识不匹配" in result.stderr
finally:
    record.write_bytes(original)
assert "running" in cli("status")
