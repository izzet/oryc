---
name: oryc
description: Open PDF, PNG, JPEG, WebP, or Markdown artifacts in the user's Oryc Windows viewer. Use when asked to show or open an artifact in Oryc, including files on SSH hosts.
---

# Oryc

Find the exact artifact the user wants opened. Run the Oryc launcher from the user's Windows machine. Quote each path as a single argument.

```powershell
oryc 'C:\scratch\chart.png'
oryc --remote devbox '/work/output/paper.pdf'
oryc --remote devbox '/work/docs/report.md' --root '/work'
```

Use the user's SSH alias and an absolute remote path. For Markdown with assets or links outside its folder, pass the enclosing project directory as `--root` on the same machine as the file. Oryc watches the original file for updates. Authentication prompts appear in Oryc.

If the agent is running remotely and lacks access to a Windows shell, give the user a full `alias:/absolute/path` to select in Herdr. If the Oryc Herdr plugin is enabled and the terminal can render OSC 8 hyperlinks, the agent can also show a Ctrl-clickable link. Use the configured SSH alias and percent-encode each query value. If the alias is unknown, ask for it.

```sh
printf '\033]8;;oryc://open?host=devbox&path=%s\033\\%s\033]8;;\033\\\n' \
  '%2Fwork%2Foutput%2Fchart.png' 'Open chart.png in Oryc'
```

When the user asks you to inspect the artifact yourself, use the available file or image tools. Oryc displays it on the user's desktop.
