<h1>
  <img src="rust/oryc-desktop/icons/oryc.png" width="80" height="80" alt="" />
  <br />
  Oryc
</h1>

[![ci](https://github.com/izzet/oryc/actions/workflows/ci.yml/badge.svg)](https://github.com/izzet/oryc/actions/workflows/ci.yml)
[![codecov](https://codecov.io/gh/izzet/oryc/graph/badge.svg)](https://codecov.io/gh/izzet/oryc)
[![release](https://img.shields.io/github/v/release/izzet/oryc)](https://github.com/izzet/oryc/releases)
[![license](https://img.shields.io/github/license/izzet/oryc)](LICENSE)

**Local files. Remote machines. One reader.**

Oryc is a desktop viewer for PDFs, images and Markdown, on your computer or over SSH. When a build, script or coding agent changes the file, Oryc updates it in place and keeps your position.

[Website](https://oryc.app/) · [Download](https://github.com/izzet/oryc/releases/latest) · [Documentation](#documentation)

![Oryc showing a figure in a remote PDF](docs/images/oryc-pdf.png)

## What it does

- **PDFs:** selectable text, outline, search, citation previews, dark and inverted
  pages, print.
- **Images:** pixel colors, measurements, crosshair, zoom and fullscreen for PNG, JPEG
  and WebP.
- **Markdown:** preview and source, highlighted code, Mermaid diagrams, PDF export.
- **SSH:** open remote files over SFTP. There is nothing to mount or install on the
  host.
- **Live reload:** your page, zoom and scroll position survive every rebuild. A failed
  build leaves the last good version on screen.
- **Comments:** mark up any file and trade replies with a coding agent.
- **Command line:** open, point, comment and export from a terminal, or from a remote
  host through the optional bridge.

There is no account, cloud service or telemetry. [Security](docs/security.md) explains
what Oryc connects to and what the bridge changes on a remote host.

## Install

| Platform         | Status    |
| ---------------- | --------- |
| Windows (64-bit) | Available |
| macOS            | Planned   |
| Linux            | Planned   |

### Windows

1. Download `Oryc-windows-x64-setup.exe` from the
   [latest release](https://github.com/izzet/oryc/releases/latest).
2. Run it. The installer is not code-signed yet, so Windows may show a SmartScreen
   warning. Compare the file with the `.sha256` file in the release, then choose
   **More info** and **Run anyway**.

The installer works for your user account only. It adds `oryc` to your `PATH`, adds
Oryc to **Open with**, and starts the [bridge](docs/security.md#the-bridge) when you
sign in. Your default apps do not change.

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

Scoop installs the same programs but does not add **Open with** entries or start the
bridge at sign-in. For files over SSH or WSL, run `oryc bridge start`. Scoop will not
update Oryc while the bridge is running, so run `oryc bridge stop` first.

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

With a coding agent:

```sh
npx skills add izzet/oryc --skill oryc -g
oryc open --id chart out/chart.png
oryc annotate --id chart --rect "120,80,300,160" --message "The legend overlaps the plot"
oryc comment list --id chart --json
```

See [Oryc with coding agents](docs/agents.md), which also covers agents on remote
hosts.

## Documentation

Using Oryc:

- [Using Oryc](docs/usage.md)
- [Coding agents and the bridge](docs/agents.md)
- [SSH support](docs/ssh-support-matrix.md)
- [Security](docs/security.md)

Working on Oryc:

- [Contributing](CONTRIBUTING.md)
- [Architecture](docs/architecture.md)
- [Tooling and releases](docs/tooling.md)
- [Testing](docs/verification.md)
- [Citation previews](docs/citation-previews.md)

## License

[MIT](LICENSE)
