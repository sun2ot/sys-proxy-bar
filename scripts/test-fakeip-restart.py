#!/usr/bin/env python3
"""Test cached Fake-IP traffic across real Mihomo restarts without external networking."""

import pathlib
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time

MIHOMO = pathlib.Path(sys.argv[1]).resolve()
STOP = threading.Event()
DOMAIN = "cache-test.invalid"
ECHO = b"fixture echo"


def udp_dns():
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    sock.bind(("127.0.0.1", 0))
    sock.settimeout(0.2)

    def serve():
        with sock:
            while not STOP.is_set():
                try:
                    query, address = sock.recvfrom(8192)
                except socket.timeout:
                    continue
                # Only synthetic local queries are sent by this fixture.
                question_type = 12
                while query[question_type]:
                    question_type += query[question_type] + 1
                question_type += 1
                answer = b""
                if struct.unpack_from("!H", query, question_type)[0] == 1:
                    answer = (
                        b"\xc0\x0c" + struct.pack("!HHIH", 1, 1, 60, 4)
                        + socket.inet_aton("127.0.0.1")
                    )
                header = query[:2] + struct.pack("!HHHHH", 0x8180, 1, bool(answer), 0, 0)
                sock.sendto(header + query[12:question_type + 4] + answer, address)

    threading.Thread(target=serve, daemon=True).start()
    return sock.getsockname()[1]


def tcp_echo():
    sock = socket.socket()
    sock.bind(("127.0.0.1", 0))
    sock.listen()
    sock.settimeout(0.2)

    def serve():
        with sock:
            while not STOP.is_set():
                try:
                    conn, _ = sock.accept()
                except socket.timeout:
                    continue
                with conn:
                    conn.settimeout(2)
                    try:
                        conn.sendall(conn.recv(128))
                    except OSError:
                        pass

    threading.Thread(target=serve, daemon=True).start()
    return sock.getsockname()[1]


def unused_port(kind=socket.SOCK_STREAM):
    with socket.socket(socket.AF_INET, kind) as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def fake_dns_answer(port):
    query = (
        struct.pack("!HHHHHH", 0x4265, 0x100, 1, 0, 0, 0)
        + b"".join(bytes([len(label)]) + label.encode() for label in DOMAIN.split("."))
        + b"\x00" + struct.pack("!HH", 1, 1)
    )
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        sock.settimeout(2)
        sock.sendto(query, ("127.0.0.1", port))
        response, _ = sock.recvfrom(8192)
        assert response[:2] == query[:2] and struct.unpack_from("!H", response, 6)[0] >= 1
        address = socket.inet_ntoa(response[-4:])
        assert address.startswith("198.18."), address
        return address


def via_proxy(port, fake_address, echo_port):
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=2) as sock:
            sock.settimeout(2)
            with sock.makefile("rb") as stream:
                sock.sendall(b"\x05\x01\x00")
                assert stream.read(2) == b"\x05\x00"
                sock.sendall(
                    b"\x05\x01\x00\x01" + socket.inet_aton(fake_address)
                    + struct.pack("!H", echo_port)
                )
                reply = stream.read(4)
                if len(reply) < 4 or reply[:2] != b"\x05\x00":
                    return False
                if reply[3] == 1:
                    stream.read(6)
                elif reply[3] == 4:
                    stream.read(18)
                elif reply[3] == 3:
                    stream.read(stream.read(1)[0] + 2)
                sock.sendall(ECHO)
                return stream.read(len(ECHO)) == ECHO
    except (OSError, AssertionError):
        return False


def start(directory, config, proxy, label):
    path = directory / f"{label}.log"
    log = path.open("wb")
    core = subprocess.Popen(
        [str(MIHOMO), "-d", str(directory), "-f", str(config)],
        stdout=log, stderr=subprocess.STDOUT,
    )
    try:
        deadline = time.monotonic() + 8
        while time.monotonic() < deadline and core.poll() is None:
            try:
                with socket.create_connection(("127.0.0.1", proxy), timeout=0.2):
                    pass
                time.sleep(0.2)
                return core, log
            except OSError:
                time.sleep(0.05)
        raise RuntimeError(path.read_text())
    except BaseException:
        core.kill()
        core.wait()
        log.close()
        raise


def shutdown(core, log, graceful):
    if graceful:
        core.terminate()
    else:
        core.kill()
    try:
        core.wait(timeout=5)
    except subprocess.TimeoutExpired:
        core.kill()
        core.wait()
        raise
    finally:
        log.close()


def test(directory, persist, graceful, upstream, echo_port):
    directory.mkdir()
    dns = unused_port(socket.SOCK_DGRAM)
    proxy = unused_port()
    config = directory / "config.yaml"
    config.write_text(f"""mixed-port: {proxy}
mode: rule
log-level: debug
ipv6: false
profile:
  store-selected: true
  store-fake-ip: {str(persist).lower()}
dns:
  enable: true
  listen: 127.0.0.1:{dns}
  ipv6: false
  enhanced-mode: fake-ip
  fake-ip-range: 198.18.0.1/16
  nameserver: ['udp://127.0.0.1:{upstream}']
  fake-ip-filter: []
sniffer:
  enable: false
rules:
  - DOMAIN,{DOMAIN},DIRECT
  - MATCH,REJECT
""")
    core, log = start(directory, config, proxy, "before")
    try:
        fake_address = fake_dns_answer(dns)
        assert via_proxy(proxy, fake_address, echo_port), (directory / "before.log").read_text()
    finally:
        shutdown(core, log, graceful)

    core, log = start(directory, config, proxy, "after")
    try:
        # Model an app waking up with a still-cached DNS answer: do not re-query.
        forwarded = via_proxy(proxy, fake_address, echo_port)
        assert forwarded == (persist and graceful), (directory / "after.log").read_text()
    finally:
        shutdown(core, log, True)
    if not forwarded:
        assert "fake DNS record" in (directory / "after.log").read_text()
    print(f"store-fake-ip={persist}, graceful={graceful}, old Fake-IP forwarded={forwarded}")


try:
    upstream = udp_dns()
    echo = tcp_echo()
    with tempfile.TemporaryDirectory(prefix="relay-fakeip-") as fixture:
        for persist, graceful in [(False, True), (True, False), (True, True)]:
            test(pathlib.Path(fixture) / f"{persist}-{graceful}", persist, graceful, upstream, echo)
finally:
    STOP.set()
