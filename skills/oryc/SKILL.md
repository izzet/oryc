---
name: oryc
description: Open PDF, PNG, JPEG, WebP, or Markdown artifacts in the user's Oryc Windows viewer. Use when asked to show or open an artifact in Oryc, including files on SSH hosts.
---

# Oryc

Find the exact artifact the user wants opened. Run the Oryc launcher from the user's Windows machine. Quote each path as a single argument.

```powershell
oryc open 'C:\scratch\chart.png'
oryc open --remote devbox '/work/output/paper.pdf'
oryc open --remote devbox '/work/docs/report.md' --root '/work'
```

When the user wants separate windows, run `oryc open --new-window <path>` once per file. A regular open reuses the main window. If an older launcher does not list `open` in `oryc --help`, it accepts a path directly for regular opens.

To point out part of an image, choose a unique Oryc ID when opening it or get its existing ID with `oryc list --json`. Use source-pixel coordinates measured from the top-left corner of the image.

```powershell
oryc open --new-window --id chart 'C:\scratch\chart.png'
oryc annotate --id chart --rect '120,80,300,160' --message 'The legend overlaps the plot'
```

Annotations are temporary and limited to PNG, JPEG, and WebP. A new annotation replaces the previous highlight in the same view. If the file is replaced in the window, use `oryc list --json` to find the current ID.

Use the user's SSH alias and an absolute remote path. For Markdown with assets or links outside its folder, pass the enclosing project directory as `--root` on the same machine as the file. Oryc watches the original file for updates. Authentication prompts appear in Oryc.

If the agent is running remotely and lacks access to a Windows shell, give the user a full `alias:/absolute/path` to select in Herdr. If the Oryc Herdr plugin is enabled and the terminal can render OSC 8 hyperlinks, the agent can also show a Ctrl-clickable link. Use the configured SSH alias and percent-encode each query value. If the alias is unknown, ask for it.

```sh
printf '\033]8;;oryc://open?host=devbox&path=%s\033\\%s\033]8;;\033\\\n' \
  '%2Fwork%2Foutput%2Fchart.png' 'Open chart.png in Oryc'
```

When the user asks you to inspect the artifact yourself, use the available file or image tools. Oryc displays it on the user's desktop.
