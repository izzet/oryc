#!/usr/bin/env python3
"""Herdr selection and link-click handler for Linux and macOS panes."""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import urllib.parse


def main() -> int:
    try:
        raw = os.environ.get("HERDR_PLUGIN_CONTEXT_JSON", "")
        if not raw:
            raise ValueError("Missing HERDR_PLUGIN_CONTEXT_JSON.")
        ctx = json.loads(raw)

        ssh_host = None
        root = None

        if ctx.get("invocation_source") == "link_click":
            url = str(ctx.get("clicked_url") or "")
            match = re.match(r"^oryc://open\?([^#]+)$", url)
            if not match:
                raise ValueError("Expected an Oryc artifact link.")
            fields: dict[str, str] = {}
            for pair in match.group(1).split("&"):
                if "=" not in pair:
                    raise ValueError("Invalid Oryc link parameters.")
                key, value = pair.split("=", 1)
                if (
                    key not in {"host", "path", "root"}
                    or not value
                    or key in fields
                    or re.search(r"%(?![0-9a-fA-F]{2})", value)
                ):
                    raise ValueError("Invalid Oryc link parameters.")
                fields[key] = urllib.parse.unquote(value)
            if "host" not in fields or "path" not in fields:
                raise ValueError("Expected host and path parameters in Oryc link.")
            ssh_host = fields["host"]
            path = fields["path"]
            root = fields.get("root")
        else:
            path = str(ctx.get("selected_text") or "").strip()
            if not path:
                raise ValueError(
                    "Select a file path such as /work/chart.png or devbox:/work/chart.png."
                )
            quoted = re.match(r'^([\'`"])(.+)\1$', path)
            if quoted:
                path = quoted.group(2)
            if not re.match(r"^[a-zA-Z]:[/\\]", path):
                remote_match = re.match(r"^([^:]+):(/.+)$", path)
                if remote_match:
                    ssh_host = remote_match.group(1)
                    path = remote_match.group(2)

        if not re.search(r"\.(pdf|png|jpe?g|webp|svg|mmd|mermaid|md|markdown)$", path, re.IGNORECASE) or re.search(
            r'[\x00-\x1f"]', path
        ):
            raise ValueError("Expected one PDF, PNG, JPEG, WebP, SVG, Mermaid, or Markdown path.")

        if ssh_host:
            if not re.match(r"^[a-zA-Z0-9_.@][a-zA-Z0-9_.@-]*$", ssh_host) or not re.match(
                r"^/[^/]", path
            ):
                raise ValueError("Use an SSH alias and an absolute path.")
            open_args = ["open", "--remote", ssh_host, path]
        else:
            if re.match(r"^[a-zA-Z]:[/\\]", path) or path.startswith("\\\\"):
                raise ValueError("Select a POSIX path on this host or include the SSH alias.")
            if not path.startswith("/"):
                pane_cwd = str(ctx.get("focused_pane_cwd") or "").strip()
                if not pane_cwd.startswith("/"):
                    raise ValueError(
                        "Use an absolute path or run from a pane with a working directory."
                    )
                path = os.path.normpath(os.path.join(pane_cwd, path))
            open_args = ["open", path]

        if root:
            if (
                not re.search(r"\.(md|markdown)$", path, re.IGNORECASE)
                or re.search(r'[\x00-\x1f"]', root)
                or not re.match(r"^/(?:[^/]|$)", root)
            ):
                raise ValueError("Use an absolute Markdown root on this host.")
            open_args.extend(["--root", root])

        launcher = shutil.which("oryc")
        if not launcher:
            for candidate in (
                "/Applications/Oryc.app/Contents/MacOS/oryc",
                os.path.expanduser("~/.local/bin/oryc"),
            ):
                if os.path.isfile(candidate) and os.access(candidate, os.X_OK):
                    launcher = candidate
                    break

        script_dir = os.path.dirname(os.path.abspath(__file__))
        cmd = (
            [launcher, *open_args]
            if launcher
            else [sys.executable, os.path.join(script_dir, "oryc-client.py"), *open_args]
        )
        return subprocess.run(cmd).returncode
    except Exception as exc:
        sys.stderr.write(f"{exc}\n")
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
