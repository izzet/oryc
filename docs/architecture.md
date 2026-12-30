# Architecture

Oryc is a Rust and [Tauri 2](https://v2.tauri.app) desktop app with a Svelte
interface. PDFs are drawn by [PDF.js](https://mozilla.github.io/pdf.js/), which ships
with the app. It carries PDF.js's modern and legacy builds, and at startup loads the
legacy one only in a web view that lacks an API the modern one calls, such as Safari
before 26.2.

## Parts

| Part                         | What it is                                                                           |
| ---------------------------- | ------------------------------------------------------------------------------------ |
| `rust/oryc-core`             | Opening, watching and caching files, SSH, comments and settings                      |
| `rust/oryc-desktop`          | The desktop app, `oryc-desktop`: windows, printing, installer and system integration |
| `rust/oryc-cli`              | The command line, `oryc`                                                             |
| `rust/oryc-bridge`           | The background process that lets remote hosts call `oryc`                            |
| `typescript/oryc-desktop-ui` | The interface: PDF, image and Markdown viewers, SSH browser and comments             |
| `integrations/herdr`         | The Herdr plugin and the Python client the bridge installs on remote hosts           |
| `skills/oryc`                | Instructions for coding agents                                                       |
| `typescript/website`         | The website, which also publishes the user guides from `docs`                        |
| `tools`                      | Build, test and release helpers, and two early prototypes kept for reference         |

Inside `oryc-core`:

| File             | Responsibility                                                  |
| ---------------- | --------------------------------------------------------------- |
| `launch.rs`      | Tells local paths from `host:/path` and validates both          |
| `app.rs`         | Owns the open document and its refresh loop                     |
| `ssh.rs`         | SSH config, authentication, host keys and SFTP                  |
| `auth.rs`        | Passes sign-in questions to the window and answers back         |
| `cache.rs`       | Temporary copies of documents, and cleanup after a crash        |
| `control.rs`     | Lets the command line find and control open windows             |
| `comments.rs`    | Stores comments                                                 |
| `bridge.rs`      | The bridge protocol and the rules for what remote hosts may ask |
| `persistence.rs` | Reads and writes settings under a file lock                     |

The command line uses `oryc-core` without its SSH and async features, so it starts
quickly and never opens a connection itself.

## Opening a file

```mermaid
flowchart LR
  CLI[oryc] --> Desktop[oryc-desktop]
  Home[Home, recent files, SSH browser] --> Desktop
  Desktop --> Source[Local file or SFTP]
  Source --> Snapshot[Temporary copy]
  Snapshot --> Viewer[PDF, image or Markdown viewer]
  Viewer -->|rendered or rejected| Desktop
```

`oryc` checks its arguments, resolves relative paths, starts the desktop app
beside it, and exits. Sign-in questions always appear in the window, not in the
terminal.

Each window shows one document with its own watcher, SSH connection and cache session.
On Windows each window runs in its own process; on macOS one process hosts all open
windows so Oryc keeps a single Dock icon. Replacing or closing the document cancels
its watcher, its connection and any open question. Every document and version has an
ID, so a late result for an old one is ignored.

## Updating a file

1. Local files use file system notifications and polling. Remote files are polled
   over SFTP for size and modification time.
2. Two matching readings in a row mean the writer has finished. A periodic download
   and hash catches changes that keep the same size and time.
3. The new version is copied to a separate temporary file. The interface receives an
   ID for that copy, not a path.
4. The viewer renders it out of sight and restores the page, position, zoom and
   rotation.
5. If rendering succeeds, the new version replaces the old one. If it fails, the old
   one stays.

Successful rendering is what counts as valid, not the file name or header. After a
network error, Oryc keeps the current version and retries with increasing delays. It
does not retry on its own after a refused host key or failed sign-in.

## Files shared by several windows

Settings and recent files are shared. Every change takes a file lock, reads the
current version, and replaces the file in one step, so windows do not overwrite each
other. Each process has its own cache folder. Cleanup removes only folders whose
process is gone.

[Security](security.md) covers trust, stored data and the bridge.
