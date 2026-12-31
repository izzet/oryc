# Oryc with coding agents

An agent can open what it made in Oryc, point at part of it, and read the comments
you leave. Everything goes through the `oryc` command.

## Install the skill

The [Oryc skill](../skills/oryc/SKILL.md) teaches an agent these commands:

```sh
npx skills add izzet/oryc --skill oryc -g
```

## Ask for fixes

1. Open the file in Oryc and comment on what you want changed.
2. Tell your agent: "Address my comments in Oryc."
3. The agent reads the comments, edits the source, rebuilds the file and replies.
4. The new version appears in place. Resolve the comments you are happy with.

Oryc does not notify your agent when you add a comment. Ask it each time, or ask it
to stay and answer as you comment, which it does with `oryc comment list --wait`.

## Open and point

```sh
oryc open --id chart out/chart.png
oryc inspect --id chart --wait
oryc annotate --id chart --rect "120,80,300,160" --message "The legend overlaps the plot"
```

`inspect --wait` returns once the file is first on screen. `annotate` adds a temporary
highlight that clears when the file next changes. `show` takes the same position
options and only moves the view.

| File     | Position                              | Units                                |
| -------- | ------------------------------------- | ------------------------------------ |
| Image    | `--rect X,Y,WIDTH,HEIGHT`             | Pixels from the top left             |
| PDF      | `--page N`, with an optional `--rect` | Percent of the page, before rotation |
| Markdown | `--heading "Exact text"`              | None                                 |

## Trade comments

Comments stay with the document until someone resolves or deletes them.

```sh
oryc comment list --id chart --status open --json
oryc comment reply --id chart --comment c1 --message "Moved the legend below the plot"
oryc comment resolve --id chart --comment c1
```

You can pass a file path instead of `--id` when no window is open.

When a change rewrites what a comment quotes, the agent can point the comment at
the new text, or at a new region of an image:

```sh
oryc comment move --id paper --comment c1 --quote "Latency stays flat until 80% load."
```

Your words stay as you wrote them, and the comment shows that it moved.

```sh
oryc comment list --id chart --wait --json
```

With `--wait`, `comment list` returns only the open comments where you wrote last.
If there are none, it blocks until you write one. It exits with an error after
`--timeout` seconds, which is 300 by default and at most.

## Manage windows

```sh
oryc list --json
oryc inspect --id chart --json
oryc focus --id chart
oryc close --id chart
```

`oryc --help` lists every command.

## Call Oryc from a remote host

When your agent runs on an SSH host, the bridge lets it call `oryc` there and have
the file open on your desktop.

On your own computer, add the host:

```sh
oryc bridge add devbox
oryc bridge status
```

The bridge starts when you add a host and, after that, whenever you open Oryc. It does
not start when you sign in, so after a restart open Oryc or run `oryc bridge start`
before your agent needs it.

On the host, use `oryc` with ordinary paths:

```sh
oryc open --id chart ./out/chart.png
```

The bridge writes two files on the host and gives it some control over your open
windows. Read [what the bridge changes](security.md#the-bridge) before you add a
shared machine. The host needs Python 3.6 or newer.

If `oryc` is not found on the host, add `~/.local/bin` to its `PATH`.

### Hosts that need a password, a code or a jump host

The bridge cannot type a password for you. Instead, you can delegate these hosts to an
OpenSSH `ControlMaster` session and sign in once in your terminal.

On macOS:

```sh
oryc bridge add cluster --openssh
oryc bridge reconnect cluster
```

On Windows, OpenSSH runs inside WSL:

```sh
oryc bridge add cluster --wsl
oryc bridge reconnect cluster
```

Put a distribution name after `--wsl` if you do not want the default one. When the
session ends, `oryc bridge status` reports `auth_needed`; run `reconnect` again.

## Herdr

[Herdr](https://herdr.dev) users can install the Oryc plugin, which opens selected
paths and `oryc://` links:

```sh
herdr plugin install izzet/oryc/integrations/herdr
```

```toml
[[keys.command]]
key = "prefix+o"
type = "plugin_action"
command = "oryc.open"
description = "Open in Oryc"
```

The bridge also connects to machines enabled in Herdr. Turn that off with
`oryc bridge herdr-sync off`.
