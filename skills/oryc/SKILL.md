---
name: oryc
description: Open PDF, PNG, JPEG, WebP, or Markdown artifacts in the user's Oryc desktop viewer. Use when asked to show or open an artifact in Oryc, including files on SSH hosts.
---

# Oryc

Find the exact artifact the user wants opened. Run the `oryc` command on the machine that shows Oryc, or on a remote host connected through the Oryc bridge. Quote each path as a single argument.

```sh
oryc open 'out/chart.png'
oryc open --remote devbox '/work/output/paper.pdf'
oryc open --remote devbox '/work/docs/report.md' --root '/work'
```

Named opens with `--id ID` get their own dedicated window (or replace that `--id`'s existing window if it is already open). Unnamed `oryc open <path>` also opens each file path in its own deterministic hash-ID window and focuses/reuses that window if the same path is opened again. If an older launcher does not list `open` in `oryc --help`, it accepts a path directly for regular opens.

To point out part of an image, choose a unique Oryc ID when opening it or get its existing ID with `oryc list --json`. Use source-pixel coordinates measured from the top-left corner of the image.

```sh
oryc open --id chart 'out/chart.png'
oryc annotate --id chart --rect '120,80,300,160' --message 'The legend overlaps the plot'
```

Use `oryc wait --id chart --ready` before reporting that a preview rendered. Use `oryc inspect --id chart --json` for status and rendered revision. If the file is replaced in the window, use `oryc list --json` to find the current ID.

PDF anchors use `--page N` with an optional `--rect` in percentages of the unrotated page. Markdown anchors use `--heading "Exact heading text"`. Use the same anchors with `oryc show --id ID` to navigate, or use `oryc annotate --id ID --clear` to remove the temporary highlight. Use `oryc focus --id ID` or `oryc close --id ID` when the user wants a specific window focused or closed.

To read, reply to, or resolve persistent user comments (`~/.oryc/comments/`) on any open window (`--id ID`) or file path:

```sh
oryc comment list --id chart --status open --json
oryc comment reply --id chart --comment c1 --message "Moved the legend out of the plot area."
oryc comment resolve --id chart --comment c1
```

`oryc inspect --id ID --json` also reports `open_comments`. Use `oryc comment list TARGET --json` when no window is open.

Use the user's SSH alias and an absolute remote path. For Markdown with assets or links outside its folder, pass the enclosing project directory as `--root` on the same machine as the file. Oryc watches the original file for updates. Authentication prompts appear in Oryc.

If the agent is running remotely with an active Oryc bridge (`~/.oryc/bridge.json` or `ORYC_BRIDGE_ADDR`), call `oryc` (or `~/.local/bin/oryc` if `~/.local/bin` is not in `PATH`) directly with local paths on that machine (relative or absolute)—the bridge maps them to the SSH alias on the user's machine (for `--wsl` hosts on Windows that need a password or MFA, `oryc bridge status` reports `auth_needed` until the user runs `oryc bridge reconnect HOST` once):

```sh
oryc open --id chart /work/output/chart.png
oryc wait --id chart --ready
oryc annotate --id chart --rect '120,80,300,160' --message 'Legend overlaps'
```

If no bridge is configured and the agent lacks a shell on the user's machine, give the user a full `alias:/absolute/path` to select in Herdr. If the Oryc Herdr plugin is enabled and the terminal can render OSC 8 hyperlinks, the agent can also show a Ctrl-clickable link. Use the configured SSH alias and percent-encode each query value. If the alias is unknown, ask for it.

```sh
printf '\033]8;;oryc://open?host=devbox&path=%s\033\\%s\033]8;;\033\\\n' \
  '%2Fwork%2Foutput%2Fchart.png' 'Open chart.png in Oryc'
```

When the user asks you to inspect the artifact yourself, use the available file or image tools. Oryc displays it on the user's desktop.
