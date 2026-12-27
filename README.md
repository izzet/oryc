<h1>
  <img src="rust/oryc-desktop/icons/oryc.png" width="80" height="80" alt="" />
  <br />
  Oryc
</h1>

[![ci](https://github.com/izzet/oryc/actions/workflows/ci.yml/badge.svg)](https://github.com/izzet/oryc/actions/workflows/ci.yml)
[![release](https://img.shields.io/github/v/release/izzet/oryc)](https://github.com/izzet/oryc/releases)
[![license](https://img.shields.io/github/license/izzet/oryc)](LICENSE)

**Local files. Remote machines. One reader.**

A fast desktop viewer for local and SSH/SFTP PDFs, images, and Markdown — with live reload and two-way coding-agent integration.

Oryc opens local files and remote SSH/SFTP artifacts without mounting remote filesystems or running a remote daemon. When a remote build, plot script, or coding agent updates a file, Oryc reloads it in place while preserving your page, zoom, scroll position, and comments.

## Features

- **PDF viewer:** continuous PDF.js rendering with selectable text, outline, search, rotation, Original/Dark/Invert page modes, interactive hover citation previews for bibliography references, and print support.
- **Image inspector:** PNG, JPEG, and WebP viewer with crisp pixel sampling, crosshair readout, right-drag pixel-snapped measurement, Inspector color history, copy selection as PNG, fullscreen (`F11`), and full-resolution printing.
- **Markdown reader:** Preview and Source modes, Standard/Wide reading widths, per-document zoom (`Ctrl++`/`-`/`0` and `Ctrl+wheel`), Outline & Find, multi-language syntax highlighting with top-left language labels and code block **Select** occurrence matching, offline Mermaid diagrams, image lightbox, Print, and PDF export (UI and headless `oryc export`).
- **Live reload over local disk or SSH/SFTP:** atomic snapshot updates preserve your exact view and retain the last valid preview through partial writes or failed rebuilds.
- **Two-way anchored comments:** attach comments to PDF text/boxes, image regions, or Markdown selections and exchange replies/resolutions with coding agents via `oryc comment`.
- **CLI & remote bridge:** open, focus, inspect, wait for, annotate, comment on, and export documents from your desktop or from remote SSH sessions via `oryc-bridge` (including WSL `ControlMaster` transport on Windows for MFA/ProxyJump hosts).
- **Local-only security:** credentials and host-key decisions stay in memory and system trust files — no telemetry, no cloud service, and no remote daemon required. See [security boundaries](docs/security.md).

## Install

> **Platform status:** Windows (x64) has native release builds today. macOS and Linux desktop builds are planned separately.

### Windows installer (recommended)

Download `Oryc_<version>_x64-setup.exe` from the [GitHub Releases page](https://github.com/izzet/oryc/releases) and run it:

- Installs **Oryc** per-user (Start menu + Windows Jump List) and puts `oryc.exe` on your user `PATH`.
- Registers Oryc in File Explorer's **Open with** menu for PDF, Markdown, PNG, JPEG, and WebP without changing your existing default apps.
- Installs `oryc-bridge.exe` beside `oryc.exe` and starts it at logon for remote SSH workflows.
- Uninstall anytime from **Windows Settings → Installed apps**.

> **SmartScreen note:** Release installers are currently unsigned, so Windows SmartScreen may show a warning on first run. Choose **More info → Run anyway** (or verify the `.sha256` checksum attached to each release).

### From source (Windows)

Requires the Rust MSVC toolchain, Visual Studio C++ build tools, WebView2, Node.js, `pnpm`, and Windows OpenSSH:

```powershell
git clone https://github.com/izzet/oryc.git
cd oryc
pnpm install --frozen-lockfile
just install
```

`just package` (or `pnpm package`) builds the NSIS installer without running setup. Use `just` to list all recipes.

## Usage

Open local or SSH/SFTP files from the terminal or your file manager. Every file opens in its own window identified by `--id` or a deterministic hash of its path; reopening the same target focuses and updates that window. Bare `oryc` (or `oryc open`) opens the Home window.

```powershell
oryc
oryc "C:\papers\main.pdf"
oryc devbox:/home/alice/projects/paper/main.pdf
oryc --remote devbox "/home/alice/papers with spaces/main.pdf"
oryc devbox:/tmp/screenshot.png
oryc devbox:/project/docs/report.md --root /project
```

- **Images:** open at **1:1** when the whole image fits, or **Fit image** for larger images. Use `Ctrl+wheel` to zoom, `Space+drag` to pan, left-click to pin a pixel color, right-drag to measure a region, and `F11` for fullscreen.
- **Markdown:** inline PNG, JPEG, and WebP images load from relative paths on the document's source (use `--root` to allow sibling folders like `../assets`). Relative links open in Oryc, HTTP(S) links open in your browser, and external network images are skipped.

### Keyboard shortcuts

| Shortcut                       | Action                                              |
| ------------------------------ | --------------------------------------------------- |
| `Ctrl+O` / `Ctrl+W`            | Open local file / close document                    |
| `Ctrl+F`                       | Find in document (PDF & Markdown)                   |
| `Ctrl+B`                       | Toggle Outline sidebar (PDF & Markdown)             |
| `Alt+C`                        | Toggle Comments sidebar (PDF, Markdown & Image)     |
| `Ctrl+P`                       | Print document or image                             |
| `Ctrl+Shift+P`                 | Export Markdown to PDF                              |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Zoom in / out / reset (`Ctrl+wheel` also zooms)     |
| `Alt+Left`                     | Jump back after an internal PDF/citation navigation |
| `F11`                          | Toggle fullscreen (Image & Markdown image lightbox) |

## Use Oryc with coding agents

Install the [Oryc skill](skills/oryc/SKILL.md) for your coding agent:

```powershell
npx skills add izzet/oryc --skill oryc -g
```

Control open windows, highlight locations, trade anchored review comments, and export Markdown to PDF directly from the CLI:

```powershell
oryc open --id failed-payment "C:\scratch\failed.png"
oryc list
oryc ls --json
oryc annotate --id failed-payment --rect '120,80,300,160' --message 'Payment failed here'
oryc annotate --id paper --page 4 --rect '10,20,40,15' --message 'Check this figure'
oryc annotate --id notes --heading 'Setup' --message 'Start here'
oryc annotate --id paper --clear
oryc show --id paper --page 4
oryc inspect --id paper --json
oryc wait --id paper --ready --timeout 30
oryc export docs/notes.md -o notes.pdf
oryc export --id notes -o notes.pdf
oryc comment list --id paper --json
oryc comment reply --id paper --comment c1 --message 'Updated figure margins'
oryc focus --id failed-payment
oryc close --id failed-payment
```

- Image rectangles use source pixels from the top-left; PDF `--page` rectangles use percentages of the unrotated page; Markdown headings use exact visible text.
- `show` navigates without adding or clearing a highlight; `annotate` replaces any active highlight and clears automatically when a new revision renders.

### Remote SSH bridge & Herdr integration

To let a remote Linux/macOS host call `oryc` directly and pop open artifacts on your local desktop:

1. Add any SSH host alias with `oryc bridge add <alias>` (or on Windows, `oryc bridge add <alias> --wsl [distro]` for hosts needing password/MFA auth, `ProxyJump`, or persistent Linux `ControlMaster` sessions, then run `oryc bridge reconnect <alias>` once). Check bridge status with `oryc bridge status`.
2. On the remote host, run `oryc open`, `oryc list`, `oryc inspect`, `oryc wait`, `oryc annotate`, `oryc show`, `oryc comment`, `oryc focus`, or `oryc close` normally (installed at `~/.local/bin/oryc`) — remote paths map automatically to your SSH alias while Oryc fetches and watches them over SFTP.
3. For [Herdr](https://github.com/izzet/herdr) users, install the **Open in Oryc** plugin locally (and on remote hosts for `oryc://` links):

```powershell
herdr plugin install izzet/oryc/integrations/herdr
```

```toml
[[keys.command]]
key = "prefix+o"
type = "plugin_action"
command = "oryc.open"
description = "Open in Oryc"
```

## Where things live

On Windows:

| Path                           | Purpose                                                                 |
| ------------------------------ | ----------------------------------------------------------------------- |
| `%USERPROFILE%\.oryc\`         | Durable settings, recents, SSH trust store, bridge hosts, and comments  |
| `%LOCALAPPDATA%\Oryc\runtime\` | Ephemeral caches, IPC locks, snapshots, and bridge daemon runtime state |

## Development

```powershell
pnpm install --frozen-lockfile
pnpm dev
```

Build the desktop app and companion CLI launcher with embedded frontend assets:

```powershell
pnpm build
& .\target\debug\oryc.exe --help
```

`oryc.exe` looks for `oryc-desktop.exe` beside itself (`ORYC_DESKTOP_PATH` can override this during development).

### Quality checks and tests

`pnpm install` sets up Lefthook Git hooks (staged Prettier/ESLint/rustfmt on commit; full fast validation on push):

```powershell
pnpm format          # apply Prettier formatting
pnpm lint:fix        # apply supported ESLint fixes
pnpm validate        # format + lint + svelte-check + JS tests + rustfmt + core tests
pnpm rust:lint       # cargo clippy across workspace with warnings denied
pnpm e2e             # built-app Windows WebView2 end-to-end suite
```

Optional real-host remote SFTP verification (overwrites only test fixtures inside the configured remote test directory):

```powershell
$env:ORYC_E2E_REMOTE_HOST = 'devbox'
$env:ORYC_E2E_REMOTE_DIR = '/tmp/oryc-e2e'
pnpm e2e --remote
```

## Documentation

- [Architecture](docs/architecture.md)
- [UX flows](docs/ux.md)
- [Security boundaries](docs/security.md)
- [SSH support matrix](docs/ssh-support-matrix.md)
- [Citation previews](docs/citation-previews.md)
- [Tooling, commits & releases](docs/tooling.md)
- [Verification](docs/verification.md)

## License

[MIT](LICENSE)
