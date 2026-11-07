# Security boundaries

- Remote application access is direct SSH/SFTP and read-only. The product never
  constructs or executes remote shell strings. Experiment/test helpers are separate.
- Host keys are checked before authentication. Unknown keys require an explicit
  GUI trust decision; changed keys block. App trust is separate from the user's
  OpenSSH files. Unsupported trust markers/patterns/certificates block rather than
  being silently ignored. Full OpenSSH policy parity is not claimed.
- Passwords and private-key passphrases use masked GUI inputs, are passed only to
  the requesting connection, and never enter settings/recents/logs. Single-secret
  Rust values use zeroizing wrappers where practical. No credential remembering.
- UI challenges are attempt-scoped and cancelled on close/replacement. Bounded
  authentication attempts and explicit Retry prevent endless password prompts.
- The webview receives binary PDF snapshots through validated opaque IDs. It has
  no general filesystem or shell capability. A snapshot from another document or
  closed source is rejected; leases prevent retirement during staging.
- PDF.js workers/assets ship locally. PDF scripting, annotation editing, and
  external annotation links are disabled. A restrictive CSP blocks remote scripts,
  object embedding and remote content fetches. Remote filenames/metadata render as
  text rather than injected HTML.
- Each window is a separate process. Settings updates use OS locks and atomic
  replacement. Cache cleanup checks resolved paths, UUID directory names and
  process leases before removal, preserving live windows and paths outside cache.
- Diagnostic UI errors contain operation context, never intentional credential or
  PDF-content logging. A persistent diagnostic log is not implemented yet.
- Built-app test hooks that write fixtures/reports or launch companion processes
  require the explicit Cargo `e2e` feature and test-directory environment variable.
  Normal builds disable these operations. Tests use fixture credentials only.
- Keep pinned dependencies reviewed and updated. No dependency audit, penetration
  test, code-signing or clean-machine installer assurance is implied by unit tests.
