# SSHPDF architecture

Status: initial implementation, 2026-11-07. See [UX](ux.md),
[verification](verification.md), and [SSH support](ssh-support-matrix.md).

## Product decisions

- Windows first; Rust, Tauri 2, Svelte + TypeScript + Vite, bundled PDF.js.
- Every Windows `sshpdf` invocation opens a **new desktop process/window**.
- One document per window; no tabs or single-instance forwarding.
- A window may replace its document through Open, SSH browsing, or recents.
- Local and SSH/SFTP documents use the same immutable-snapshot reload pipeline.
- No remote daemon, remote shell, mounts, accounts, telemetry, or saved credentials.
- Dark application chrome; original page colors by default.

## Packages and outputs

```text
sshpdf/
├── Cargo.toml                         # Rust workspace
├── Cargo.lock
├── package.json                       # root commands
├── pnpm-workspace.yaml
├── pnpm-lock.yaml
├── rust/
│   ├── sshpdf-cli/                    # console binary: sshpdf.exe
│   │   └── src/main.rs
│   ├── sshpdf-desktop/                # GUI binary: sshpdf-desktop.exe
│   │   ├── Cargo.toml
│   │   ├── build.rs
│   │   ├── tauri.conf.json
│   │   ├── capabilities/
│   │   ├── icons/
│   │   └── src/
│   │       ├── main.rs                # desktop setup, commands, launch request
│   │       └── verification.rs        # opt-in built-app test hooks
│   └── sshpdf-core/
│       └── src/
│           ├── lib.rs
│           ├── model.rs               # wire types / preferences
│           ├── launch.rs              # local vs alias:path parsing
│           ├── app.rs                 # document ownership / refresh controller
│           ├── ssh.rs                 # profiles, authentication, trust, SFTP
│           ├── auth.rs                # cancellable UI challenge broker
│           ├── cache.rs               # per-process cache and stale cleanup
│           └── persistence.rs         # locked atomic settings transactions
├── typescript/sshpdf-desktop-ui/
│   ├── package.json
│   ├── vite.config.ts
│   ├── tsconfig.json
│   ├── svelte.config.js
│   └── src/
│       ├── App.svelte                 # Home / document / dialog composition
│       ├── main.ts
│       ├── features/
│       │   ├── connection/            # connect, SFTP browser, auth / trust UI
│       │   └── reader/                # toolbar, outline, find, reading state
│       ├── lib/
│       │   ├── types.ts
│       │   ├── verification.ts        # frontend built-app test scenarios
│       │   └── pdf/reader.ts          # version-specific PDF.js adapter
│       └── styles/app.css
├── tools/                             # build/test helpers and original spikes
└── docs/
```

Files are split further when their responsibilities warrant it, rather than
creating empty modules. Both workspaces have root lockfiles. The UI package owns
its frontend dependencies and Vite/TypeScript configuration. Tauri embeds its
production output from `typescript/sshpdf-desktop-ui/dist/`.

The CLI depends on core with backend features disabled. It does not initialize
Tauri, SSH, PDF.js or an async runtime. The desktop enables the core backend.

## Launch flow

```mermaid
flowchart LR
  Terminal[sshpdf.exe] --> Parse[Parse / resolve caller-relative path]
  Parse --> Spawn[Start sibling sshpdf-desktop.exe]
  Spawn --> Request[Structured JSON open request]
  Request --> Controller[Document controller]
  Home[Home / recents / file browser] --> Controller
  Controller --> Source[Local or native SSH/SFTP source]
  Source --> Snapshot[Immutable cache snapshot]
  Snapshot --> Viewer[PDF.js viewer adapter]
  Viewer --> Confirm[Render confirmation / rejection]
  Confirm --> Controller
```

The launcher accepts no argument, one local/remote document argument, or explicit
`--remote HOST PATH`. It resolves local relative paths against the caller's current
directory, serializes a typed request as one process argument, starts its sibling
GUI executable, and exits. Each invocation creates a separate process, even when
another window is showing the same file. Console help and launch errors remain
in the terminal; authentication happens exclusively in the GUI.

The build helper builds the launcher before the desktop and supplies it as a
bundled companion executable. Installer distribution must keep the two binaries
together. PATH registration is a separate installation concern; builds do not
change the developer's user PATH.

## Document lifecycle and ownership

Each desktop process owns one document controller. Replacing or closing its
source cancels the old watcher, pending challenges and connection. Each new source
has a unique document ID; revision and generation values protect acknowledgements.
Late results cannot replace a newer source or access its cache.

The controller owns source metadata, connection state, update scheduling and the
snapshot registry. Rust owns filesystem/SSH access. Svelte owns dialogs and UI
state. The PDF adapter alone owns PDF.js loading tasks, layout, rendering, find,
outline and captured reading position.

SFTP browsing creates a cancellable connection attempt. On successful file open,
the existing authenticated session transfers to the document controller. Invalid
paths are validated before consuming the browser session, allowing recovery.

## Update protocol

1. Local files use parent-directory notifications plus metadata polling. Remote
   files use SFTP size/mtime polling (default 1s).
2. Two matching metadata observations 250ms apart debounce writes. A forced
   download/hash check every 15s catches same-size/coarse-timestamp rebuilds.
3. Transfer at most one revision per document. Enforce the configured cap (default
   250 MiB), check transfer length and pre/post metadata, then hash bytes.
4. Download each candidate into a distinct immutable cache file. Emit a state
   change exposing only its opaque snapshot ID, never a filesystem asset scope.
5. The PDF adapter parses and stages a replacement while keeping the current PDF
   visible. Render its visible viewport and restore page, fractional page offset,
   zoom mode/scale and rotation; clamp when the page count shrinks.
6. Swap only after successful rendering, then acknowledge that exact snapshot.
   An invalid revision is rejected while the old preview remains visible.
7. Snapshot leases protect in-progress IPC reads and rendering. Retirement keeps
   confirmed/pending/leased revisions and removes obsolete files.

PDF.js parse/render success is authoritative, rather than extension or header.
The adapter uses the official viewer components for selectable text, rendering
scheduling, search and link/outline navigation. Editing and PDF scripting are not
enabled. Workers, fonts, CMaps and decoding assets are bundled locally. External
annotation links are disabled in this first implementation.

On network failure, retain the preview and retry with capped exponential backoff
and jitter. Explicit cancellation and trust/auth failures require user Retry.
No background loop silently accepts a new host key or repeatedly requests secrets.

## Multiple processes and persistence

Settings and recents live in the application config directory. Every change uses
an OS file lock around a fresh read-modify-atomic-replace transaction. One window
cannot overwrite another window's unrelated recent entries using a stale copy.
The latest saved reading state for the same document wins.

Each process has its own cache directory and lease. Stale cleanup removes only
validated direct children with session UUID names and an obtainable lease. Active
windows' cache directories are preserved. PDFs are removed when their source is
closed; crash leftovers are cleaned on later startup. Credentials are never part
of persisted state. Ordinary startup shows Home and does not reconnect old files.

## Security and limits

Native connections verify user/global known_hosts and explicit app trust. Unknown
keys need a GUI decision; changed keys block. Unsupported host certificate,
CA/revocation marker and pattern policies fail closed with an explanation. Direct
password/key/agent and keyboard-interactive methods are supported by the native
transport; full OpenSSH configuration parity is not claimed.

IPC serves only opaque snapshots belonging to the current process/document.
Capabilities grant event subscription, not arbitrary filesystem or shell access.
Remote paths are SFTP data, never commands. See [security](security.md).

Release installers, clean-machine behavior, broad document compatibility and the
real latexmk workflow need their own validation; a successful test fixture run
does not establish those claims.
