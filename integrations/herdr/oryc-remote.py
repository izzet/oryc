#!/usr/bin/env python3
"""Remote Oryc CLI client speaking the loopback JSON bridge protocol."""

from __future__ import annotations

import ipaddress
import json
import os
import socket
import sys
from pathlib import Path

MAX_LINE_BYTES = 64 * 1024
USAGE = """Oryc — live previews of PDFs, images, and Markdown (remote bridge client)

Usage: oryc open [--new-window] [--id ID] (LOCAL_FILE | HOST_ALIAS:/absolute/path) [--root DIR]
       oryc open [--new-window] [--id ID] --remote HOST_ALIAS /absolute/path [--root DIR]
       oryc open --new-window
       oryc list [--json]  (alias: ls)
       oryc annotate --id ID (--rect X,Y,WIDTH,HEIGHT | --page N [--rect X,Y,WIDTH,HEIGHT] | --heading TEXT) [--message TEXT]
       oryc annotate --id ID --clear
       oryc show --id ID (--rect X,Y,WIDTH,HEIGHT | --page N [--rect X,Y,WIDTH,HEIGHT] | --heading TEXT)
       oryc focus --id ID
       oryc close --id ID
       oryc inspect --id ID [--json]
       oryc wait --id ID --ready [--timeout SECONDS] [--json]
       oryc [LOCAL_FILE | HOST_ALIAS:/absolute/path] [--root DIR]
       oryc --remote HOST_ALIAS /absolute/path [--root DIR]
"""


def load_config() -> tuple[str, str]:
    env_cfg = os.environ.get("ORYC_BRIDGE_CONFIG")
    if env_cfg:
        data = json.loads(Path(env_cfg).read_text(encoding="utf-8"))
        return str(data["addr"]), str(data["token"])

    addr = os.environ.get("ORYC_BRIDGE_ADDR")
    token = os.environ.get("ORYC_BRIDGE_TOKEN")
    if addr and token:
        return addr, token

    candidates: list[Path] = []
    xdg = os.environ.get("XDG_CONFIG_HOME")
    if xdg:
        candidates.append(Path(xdg) / "oryc" / "bridge.json")
    home = Path.home()
    candidates.append(home / ".config" / "oryc" / "bridge.json")
    candidates.append(home / "Library" / "Application Support" / "oryc" / "bridge.json")

    for path in candidates:
        if path.is_file():
            data = json.loads(path.read_text(encoding="utf-8"))
            return str(data["addr"]), str(data["token"])

    raise RuntimeError(
        "No Oryc bridge configured. Start the Oryc Herdr bridge on Windows "
        "or set ORYC_BRIDGE_ADDR and ORYC_BRIDGE_TOKEN."
    )


def read_bounded_line(sock: socket.socket) -> str:
    buf = bytearray()
    while True:
        chunk = sock.recv(4096)
        if not chunk:
            break
        nl = chunk.find(b"\n")
        if nl >= 0:
            buf.extend(chunk[:nl])
            break
        buf.extend(chunk)
        if len(buf) > MAX_LINE_BYTES:
            raise RuntimeError("Bridge response exceeds size cap")
    if not buf:
        raise RuntimeError("Bridge closed connection without a response")
    if len(buf) > MAX_LINE_BYTES:
        raise RuntimeError("Bridge response exceeds size cap")
    return buf.decode("utf-8").rstrip("\r\n")


def send_request(addr: str, token: str, args: list[str], cwd: str | None) -> dict:
    payload = (json.dumps({"token": token, "args": args, "cwd": cwd}) + "\n").encode("utf-8")
    if len(payload) > MAX_LINE_BYTES:
        raise RuntimeError("Bridge request exceeds size cap")

    if addr.startswith("unix://") or addr.startswith("/"):
        sock_path = addr[len("unix://") :] if addr.startswith("unix://") else addr
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        sock.settimeout(330.0)
        with sock:
            sock.connect(sock_path)
            sock.sendall(payload)
            return json.loads(read_bounded_line(sock))

    host, port_str = addr.rsplit(":", 1)
    host = host.strip("[]")
    port = int(port_str)
    ip = ipaddress.ip_address(host)
    if not ip.is_loopback:
        raise RuntimeError("Oryc bridge connections are restricted to loopback addresses")
    family = socket.AF_INET6 if ip.version == 6 else socket.AF_INET
    sock = socket.socket(family, socket.SOCK_STREAM)
    sock.settimeout(330.0)
    with sock:
        sock.connect((host, port))
        sock.sendall(payload)
        return json.loads(read_bounded_line(sock))


def main(argv: list[str]) -> int:
    if argv in (["--help"], ["-h"]) or (
        len(argv) == 2
        and argv[0]
        in {"open", "list", "ls", "annotate", "show", "focus", "close", "inspect", "wait"}
        and argv[1] in {"--help", "-h"}
    ):
        sys.stdout.write(USAGE)
        return 0
    if argv == ["--version"]:
        sys.stdout.write("oryc 0.1.0 (remote-bridge)\n")
        return 0
    if argv and argv[0] == "bridge":
        sys.stderr.write("oryc: oryc bridge must run on the Windows host displaying Oryc\n")
        return 1

    try:
        addr, token = load_config()
        try:
            cwd: str | None = os.getcwd()
        except OSError:
            cwd = None
        resp = send_request(addr, token, argv, cwd)
    except Exception as exc:
        sys.stderr.write(f"oryc: {exc}\n")
        return 1

    out = resp.get("stdout", "")
    err = resp.get("stderr", "")
    if out:
        sys.stdout.write(out)
    if err:
        sys.stderr.write(err)
    if resp.get("ok"):
        return 0
    code = int(resp.get("exit_code") or 1)
    return 1 if code == 0 else code


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
