<h1>
  <img src="rust/oryc-desktop/icons/oryc.png" width="80" height="80" alt="" />
  <br />
  Oryc
</h1>

[![ci](https://github.com/izzet/oryc/actions/workflows/ci.yml/badge.svg)](https://github.com/izzet/oryc/actions/workflows/ci.yml)
[![codecov](https://codecov.io/gh/izzet/oryc/graph/badge.svg)](https://codecov.io/gh/izzet/oryc)
[![release](https://img.shields.io/github/v/release/izzet/oryc)](https://github.com/izzet/oryc/releases)
[![license](https://img.shields.io/github/license/izzet/oryc)](LICENSE)

**You and your agent, on the same page.**

Oryc is a desktop app for working on PDFs, figures and Markdown with a coding agent. Point at a spot and say what you think. Your agent edits the source and replies right there, even when the file is on a remote machine.

[Website](https://oryc.app/) · [Download](https://github.com/izzet/oryc/releases/latest) · [Documentation](#documentation)

![A plot in Oryc. A comment asks to move the legend, and the agent has moved it and replied.](docs/images/oryc-comments.png)

## What it does

- **Comments:** mark up any file, ask your coding agent to go through the comments, and
  read its replies next to them.
- **PDFs:** selectable text, outline, search, citation previews, night and high-contrast
  pages, print.
- **Images:** pixel colors, measurements, crosshair, zoom and fullscreen for PNG, JPEG,
  WebP, SVG and Mermaid files.
- **Markdown:** preview and source, highlighted code, Mermaid diagrams, PDF export.
- **SSH:** open remote files over SFTP. There is nothing to mount or install on the
  host.
- **Room for the file:** one toolbar, side panels you can resize, and one-click
  switches for dark pages, wide layout and crosshair in the bottom bar.
- **Live reload:** your page, zoom and scroll position survive every rebuild. A failed
  build leaves the last good version on screen.
- **Command line:** open, point, comment and export from a terminal, or from a remote
  host through the optional bridge.

You can also use Oryc without an agent, as a viewer that keeps up with your files.
There is no account, cloud service or telemetry. [Security](docs/security.md) explains
what Oryc connects to and what the bridge changes on a remote host.

## Install

| Platform         | Status    |
| ---------------- | --------- |
| Windows (64-bit) | Available |
| macOS (12+)      | Available |
| Linux            | Available |

### Linux

On Ubuntu 24.04 or newer, or Debian 13 or newer, download `Oryc-linux-x64.deb` from
the [latest release](https://github.com/izzet/oryc/releases/latest) and install it:

```sh
sudo apt install ./Oryc-linux-x64.deb
```

Install a newer release the same way. To build from a checkout instead, install the
[Tauri build prerequisites](https://tauri.app/start/prerequisites/), then run:

```sh
pnpm install
pnpm app:install
```

### macOS

Install with [Homebrew](https://brew.sh):

```sh
brew install --cask izzet/tap/oryc
```

Or download `Oryc-macos-arm64.dmg` (Apple Silicon) or `Oryc-macos-x64.dmg` (Intel) from
the [latest release](https://github.com/izzet/oryc/releases/latest), drag `Oryc.app`
into `/Applications`, and optionally link the command-line tool into your `PATH`:

```sh
ln -sf /Applications/Oryc.app/Contents/MacOS/oryc /usr/local/bin/oryc
```

The app is not notarized yet, so macOS may block opening it, however you installed it.
If you downloaded the disk image, compare it with the `.sha256` file in the release.
Then run `xattr -cr /Applications/Oryc.app`.

### Windows

Get Oryc from the [Microsoft Store](https://apps.microsoft.com/detail/9P8J3G1J5K0W), or
install the Store version from a terminal:

```powershell
winget install --id 9P8J3G1J5K0W --source msstore
```

The Store signs Oryc and keeps it up to date.

To use the installer instead:

1. Download `Oryc-windows-x64-setup.exe` from the
   [latest release](https://github.com/izzet/oryc/releases/latest).
2. Run it. The installer is not code-signed yet, so Windows may show a SmartScreen
   warning. Compare the file with the `.sha256` file in the release, then choose
   **More info** and **Run anyway**.

Both add the `oryc` command and add Oryc to **Open with**, for your user account only.
Your default apps do not change. Install only one of them, because they share the same
settings and bridge.

[Chocolatey](https://community.chocolatey.org/packages/oryc) runs the same installer.
Use an administrator shell:

```powershell
choco install oryc
```

You can install with [Scoop](https://scoop.sh) instead:

```powershell
scoop bucket add izzet https://github.com/izzet/scoop-bucket
scoop install izzet/oryc
```

Scoop installs the same programs but does not add **Open with** entries. It will not
update Oryc while the [bridge](docs/security.md#the-bridge) is running, so run
`oryc bridge stop` first.

### From source

See [Contributing](CONTRIBUTING.md) for the tools you need, then run `pnpm app:install`.

## Use

```sh
oryc
oryc papers/main.pdf
oryc devbox:/home/alice/paper/main.pdf
```

`devbox` is a host alias from your SSH config. [Using Oryc](docs/usage.md) covers
everything else, including keyboard shortcuts.

### With a coding agent

Install the skill, which teaches your agent the `oryc` commands:

```sh
npx skills add izzet/oryc --skill oryc -g
```

Then open a file, comment on it, and tell your agent:

> Address my comments in Oryc.

The agent reads the comments, edits the source, rebuilds the file and replies. The new
version appears in the same window. [Oryc with coding agents](docs/agents.md) has the
commands and the setup for agents on remote hosts.

## Documentation

Using Oryc:

- [Using Oryc](docs/usage.md)
- [Coding agents and the bridge](docs/agents.md)
- [SSH support](docs/ssh-support-matrix.md)
- [Security](docs/security.md)
- [Privacy](docs/privacy.md)

Working on Oryc:

- [Contributing](CONTRIBUTING.md)
- [Architecture](docs/architecture.md)
- [Tooling and releases](docs/tooling.md)
- [Testing](docs/verification.md)
- [Citation previews](docs/citation-previews.md)

## License

[MIT](LICENSE)
