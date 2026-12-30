---
name: oryc
description: Open PDF, PNG, JPEG, WebP, or Markdown artifacts in the user's Oryc desktop viewer, point at part of them, and read, act on, and reply to the comments the user leaves there. Use when asked to show or open an artifact in Oryc, or to check, address, fix, or answer the user's comments, feedback, or markup on a PDF, figure, image, or Markdown file, including files on SSH hosts.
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

Use `oryc inspect --id chart --wait` before reporting that a preview rendered. Use `oryc inspect --id chart --json` for status and rendered revision. If the file is replaced in the window, use `oryc list --json` to find the current ID.

PDF anchors use `--page N` with an optional `--rect` in percentages of the unrotated page. Markdown anchors use `--heading "Exact heading text"`. Use the same anchors with `oryc show --id ID` to navigate, or use `oryc annotate --id ID --clear` to remove the temporary highlight. Use `oryc focus --id ID` or `oryc close --id ID` when the user wants a specific window focused or closed.

## Address the user's comments

When the user asks you to address their comments:

1. Find the document with `oryc list --json`, or use the path the user gave. If several are open and the request does not say which, check each one for open comments.
2. Read the open comments with `oryc comment list --id ID --status open --json`. Each has an anchor: a pixel rectangle for an image, a page with percentages or quoted text for a PDF, a heading or quoted text for Markdown. Look at that part of the file before changing anything.
3. Note `rendered_revision` from `oryc inspect --id ID --json`.
4. Edit the source that produces the file, such as the plotting script or the LaTeX, and rebuild to the same path. Do not edit the PDF or image itself. For Markdown, edit the file.
5. Run `oryc inspect --id ID --json` again. The fix is on screen once `rendered_revision` has gone up; if it has not yet, inspect again after a moment. `--wait` only waits for the first render, not for a rebuild.
6. If your change rewrote a comment's quoted text, or moved the part of an image it marks, point the comment at the new place (see below). If you removed it, leave the comment where it is.
7. Reply to each comment with what you changed, or with why you did not change it. Leave comments open so the user can check them, unless they asked you to resolve them.

To move a comment, give the new place the same way as when adding one. The user's words stay as written, and Oryc keeps the original quote beside the new one:

```sh
oryc comment move --id paper --comment c1 --quote "Latency stays flat until 80% load."
oryc comment move --id chart --comment c2 --rect '120,80,300,160'
```

Quote the text as it reads in the rendered document, not as the LaTeX or Markdown source spells it. If a PDF has it more than once, add `--page N`. In Markdown, add `--heading` with the section it is under.

The comment commands work on any open window (`--id ID`) or file path. Comments are stored in `~/.oryc/comments/` on the user's machine:

```sh
oryc comment list --id chart --status open --json
oryc comment reply --id chart --comment c1 --message "Moved the legend out of the plot area."
oryc comment resolve --id chart --comment c1
```

`oryc inspect --id ID --json` also reports `open_comments`. Use `oryc comment list TARGET --json` when no window is open.

## Stay for more comments

When the user asks you to keep answering as they comment:

```sh
oryc comment list --id chart --wait --json
```

It returns only the open comments where the user wrote last, at once if there are any, otherwise as soon as the user writes one. Address them as above, then run it again. A comment you have replied to is not returned again until the user answers. It exits with an error after `--timeout` seconds (300 by default and at most), so give your shell tool longer than that or run it in the background. Stop when the user says they are done.

## Files on SSH hosts

Use the user's SSH alias and an absolute remote path. For Markdown with assets or links outside its folder, pass the enclosing project directory as `--root` on the same machine as the file. Oryc watches the original file for updates. Authentication prompts appear in Oryc.

If the agent is running remotely with an active Oryc bridge (`~/.oryc/bridge.json` or `ORYC_BRIDGE_ADDR`), call `oryc` (or `~/.local/bin/oryc` if `~/.local/bin` is not in `PATH`) directly with local paths on that machine (relative or absolute)—the bridge maps them to the SSH alias on the user's machine (for `--wsl` hosts on Windows that need a password or MFA, `oryc bridge status` reports `auth_needed` until the user runs `oryc bridge reconnect HOST` once):

```sh
oryc open --id chart /work/output/chart.png
oryc inspect --id chart --wait
oryc annotate --id chart --rect '120,80,300,160' --message 'Legend overlaps'
```

If no bridge is configured and the agent lacks a shell on the user's machine, give the user a full `alias:/absolute/path` to select in Herdr. If the Oryc Herdr plugin is enabled and the terminal can render OSC 8 hyperlinks, the agent can also show a Ctrl-clickable link. Use the configured SSH alias and percent-encode each query value. If the alias is unknown, ask for it.

```sh
printf '\033]8;;oryc://open?host=devbox&path=%s\033\\%s\033]8;;\033\\\n' \
  '%2Fwork%2Foutput%2Fchart.png' 'Open chart.png in Oryc'
```

When the user asks you to inspect the artifact yourself, use the available file or image tools. Oryc displays it on the user's desktop.
