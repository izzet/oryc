#!/usr/bin/env python3
"""Remote Oryc CLI client speaking the loopback JSON bridge protocol."""

import ipaddress
import json
import os
import socket
import sys
from pathlib import Path
from typing import Any, Dict, List, Optional, Tuple

MAX_LINE_BYTES = 64 * 1024


def load_config() -> Tuple[str, str]:
    env_cfg = os.environ.get("ORYC_BRIDGE_CONFIG")
    if env_cfg:
        data = json.loads(Path(env_cfg).read_text(encoding="utf-8"))
        return str(data["addr"]), str(data["token"])

    addr = os.environ.get("ORYC_BRIDGE_ADDR")
    token = os.environ.get("ORYC_BRIDGE_TOKEN")
    if addr and token:
        return addr, token

    home_dir = Path.home()
    candidates: List[Path] = [home_dir / ".oryc" / "bridge.json"]
    xdg_config_dir = os.environ.get("XDG_CONFIG_HOME")
    if xdg_config_dir:
        candidates.append(Path(xdg_config_dir) / "oryc" / "bridge.json")
    candidates.append(home_dir / ".config" / "oryc" / "bridge.json")
    candidates.append(home_dir / "Library" / "Application Support" / "oryc" / "bridge.json")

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


def send_request(addr: str, token: str, args: List[str], cwd: Optional[str]) -> Dict[str, Any]:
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


def main(argv: List[str]) -> int:
    if argv and argv[0] == "bridge":
        sys.stderr.write("oryc: oryc bridge must run on the Windows host displaying Oryc\n")
        return 1

    try:
        addr, token = load_config()
        try:
            cwd: Optional[str] = os.getcwd()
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
