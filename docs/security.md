# Security

What Oryc connects to, what it stores, and what it changes on other machines. To
report a vulnerability, see [SECURITY.md](../SECURITY.md).

## In short

- Oryc has no account, cloud service or telemetry.
- Passwords and key passphrases are used for one connection and never saved.
- Opening a file over SSH is read-only and installs nothing on the remote host.
- The optional [bridge](agents.md#call-oryc-from-a-remote-host) is different: it
  writes two files in your remote home directory. See [The bridge](#the-bridge).

## Opening files over SSH

Oryc reads remote files through SFTP. It does not build or run shell commands to
open a file.

Host keys are checked before you authenticate. An unknown key shows its
fingerprint and waits for your decision. A changed key is refused. Keys you
choose to remember go into Oryc's own trust file, not your OpenSSH files. Trust
rules that Oryc cannot evaluate are refused rather than ignored; the
[SSH support page](ssh-support-matrix.md) lists them.

Password, passphrase and one-time-code prompts belong to a single connection
attempt and are cancelled when you close or replace the document. Hosts set up with
`--openssh` (macOS) or `--wsl` (Windows) authenticate through OpenSSH instead, so
OpenSSH handles the prompts and keeps the session.

## The bridge

The bridge lets a remote host open files in the Oryc on your desktop.

**When it runs.** On Windows, the installer adds the bridge to the programs that start
when you sign in, and starts it. The Microsoft Store version starts it at sign-in once
you have opened Oryc, or when a command needs it. On macOS, run
`oryc bridge autostart on` to install a LaunchAgent at
`~/Library/LaunchAgents/app.oryc.bridge.plist`, or start it on demand with
`oryc bridge start`. It connects only to hosts you add with `oryc bridge add HOST` and,
if [Herdr](https://herdr.dev) is installed, to the machines enabled in Herdr. Turn the
Herdr part off with `oryc bridge herdr-sync off`. `oryc bridge status` shows every
host.

**What it changes on the remote host.** For each connected host, the bridge uses
your OpenSSH client to open a reverse tunnel and run two short commands. They
write:

| File                  | Contents                                                                              |
| --------------------- | ------------------------------------------------------------------------------------- |
| `~/.oryc/bridge.json` | The tunnel's loopback port and an access token, readable only by your account         |
| `~/.local/bin/oryc`   | A small Python client. An existing file is kept unless it is Oryc's own earlier copy. |

`oryc bridge remove HOST` disconnects a host but leaves these files. Delete them
on that host if you no longer want them.

**What a connected host can do.** Anyone who can read `bridge.json` can use the
token while the tunnel is up. That means your account and administrators of that
host. They can:

- open files from that same host
- list open Oryc windows, including the names and paths of files from elsewhere
- navigate, highlight, focus or close those windows
- read, add, answer, resolve and delete comments

They cannot open files on your computer or on another host, or run other programs.
Add only hosts you trust with that access.

The tunnel listens on the loopback address at both ends. Each host gets its own
token, and restarting the bridge replaces it.

## What the viewer can reach

The window that shows documents receives file contents through Oryc and has no
general access to your files or a shell. A content security policy blocks remote
scripts and content. PDF scripting, PDF annotation editing and external links in
PDFs are disabled. HTTP and HTTPS links in Markdown open in your browser when you
click them. External images in Markdown are not loaded.

## What is stored on your computer

| Location                             | Contents                                                          |
| ------------------------------------ | ----------------------------------------------------------------- |
| `~/.oryc/`                           | Settings, recent files, trusted host keys, bridge hosts, comments |
| Oryc's folder in your local app data | Temporary copies of open documents, locks and the bridge log      |

On Windows, these are `%USERPROFILE%\.oryc` and `%LOCALAPPDATA%\Oryc\runtime`.
On macOS, these are `~/.oryc` and `~/Library/Application Support/Oryc/runtime`.

Temporary copies are removed when a document closes. Copies left by a crash are
removed on a later start. Uninstalling removes the runtime folder and keeps
`.oryc`.

## Limits

Oryc has not had an external security audit. Release installers are not
code-signed yet, so check the SHA-256 file attached to each release.
