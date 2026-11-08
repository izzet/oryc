# Verification — 2026-11-07

## Production application checks

The production workspace now has a console launcher (`sshpdf.exe`) and GUI app
(`sshpdf-desktop.exe`). Each CLI call starts an independent one-document window.
Svelte/TypeScript checks pass without diagnostics. Core tests cover launch routing,
atomic persistence, concurrent update merging, cache cleanup protecting live
windows, snapshot authorization and cancellation on document replacement.

The opt-in in-process Windows app harness verified selectable text, changed-PDF
rendering, page 5 at 135% with fractional scroll retained, invalid update retaining
the original canvas, independent CLI process/window creation, recent reopening,
and a real Ares PDF rendered over native SFTP. A separate disposable Linux fixture
verified the built-app trust fingerprint dialog, masked password submission,
SFTP directory listing and authenticated-session handoff into the reader.
The production remote test also passed atomic replacement with identical size
and mtime, using forced verification, while retaining page 5 and 135% zoom.

Reports are generated under `.verification/e2e/`. Run `pnpm e2e` for local checks;
set `SSHPDF_E2E_DIR` to use a separate test-data/report directory. The compact
footer checks cover temporary missing output and invalid replacements, amber
status labels, full diagnostics on demand, and unchanged reading-area height.
`pnpm e2e --remote` explicitly uses the authorized Ares experiment path and tests
atomic remote replacement with equal size/mtime. No browser debugging endpoint is
used. Screenshot/manual visual inspection was unavailable through the native
Computer Use helper; do not infer visual QA or clean-machine installer validation.

Not yet established: production encrypted-key/keyboard-interactive GUI coverage,
network fault recovery matrix, extensive color/plot and accessibility behavior,
large-document performance, release installer installation, or real latexmk flow.
The original standalone feasibility results below are historical and do not by
themselves establish these production behaviors.

## Original feasibility probes

Work performed on the actual Windows development machine, with a Linux host
accessed using the user-authorized `iit-ares` alias and
`/home/iyildirim/projects/sshpdf` experiment directory.

## Results

| Check                                                                                        | Result                                                  |
| -------------------------------------------------------------------------------------------- | ------------------------------------------------------- |
| System OpenSSH access to alias and remote directory                                          | Passed                                                  |
| Native Windows russh connection to actual Linux host                                         | Passed                                                  |
| Host key checked against existing user known_hosts                                           | Passed                                                  |
| Local Ed25519 identity authentication to actual host                                         | Passed                                                  |
| SFTP readdir, regular-file stat, bounded read, pre/post metadata checks                      | Passed                                                  |
| Two different six-page PDF revisions, both 2,221 bytes, downloaded and SHA-256 distinguished | Passed                                                  |
| Windows OpenSSH agent named-pipe/RSA authentication                                          | Passed against disposable Linux fixture                 |
| Password authentication                                                                      | Passed against disposable Linux fixture                 |
| Encrypted Ed25519 key loading and authentication                                             | Passed against disposable Linux fixture                 |
| Unknown host key rejected                                                                    | Passed against disposable Linux fixture                 |
| Changed host key rejected                                                                    | Passed against disposable Linux fixture                 |
| Hashed known_hosts entry on a nondefault port                                                | Passed against disposable Linux fixture                 |
| Tauri executable with embedded Vite assets and local PDF.js worker in WebView2               | Passed                                                  |
| Replacement PDF actually contains changed text                                               | Passed                                                  |
| Page 5, 135% zoom, in-page vertical location retained after replacement                      | Passed                                                  |
| Invalid replacement rejected, previous canvas retained                                       | Passed                                                  |
| Desktop screenshot/manual visual inspection                                                  | Unavailable: native Computer Use pipe could not connect |
| Real latexmk rebuild flow                                                                    | Not run: latexmk and pdflatex absent from remote PATH   |
| Release installer / clean Windows install                                                    | Not tested                                              |

The app self-test measured zero-based page `4`, scale `1.35`, and page fraction
`0.41962616822429905` both before and after reload. Its report is written to
`.verification/viewer-report.json` (ignored by Git). Rendering and text inspection
ran inside the built Windows app, not a browser mock. The test stages all six
pages; it does not establish large-document performance or production viewing
features such as text selection, search, outline, and virtualization.

An initial run found that PDF.js 6 uses `PDFDocumentProxy.loadingTask.destroy()`
for disposal; the harness was corrected and rerun successfully.

The real host rejects the RSA identity currently in the Windows agent. System
OpenSSH and the native harness both succeed with the local Ed25519 file instead.
No keys were added to the user's agent or remote account authorized_keys. The
agent authentication result comes from the disposable fixture, which accepts
the existing agent's public key.

## Viewer reproduction

Generate the second same-size fixture, then launch the built executable with
original, replacement, and a report destination as three positional arguments:

```powershell
python tools/make_fixture.py .verification/fixture.pdf --revision 1
python tools/make_fixture.py .verification/replacement.pdf --revision 2
& tools/viewer-verify/src-tauri/target/debug/sshpdf.exe .verification/fixture.pdf .verification/replacement.pdf .verification/viewer-report.json
```

The harness sets zoom and scroll, loads the second PDF, compares reading position
and text, then tries invalid bytes. The window should report PASS. Normal launch
with only the first path opens a PDF with Reload and a zoom input. No file dialog,
remote launch syntax, background watching, or application recents exist yet.

## SSH fixture reproduction

`tools/sftp_fixture_server.py` uses Paramiko already available on the Linux host.
It binds only loopback, permits read-only SFTP under the experiment directory,
and exits after 180 seconds. It provides no shell and installs no service. The
literal password `sshpdf-test-only` is disposable test data, not an account secret.
Fixture access is carried over a temporary local SSH port forward.

From the repository root, export the current agent's public key and upload only
the fixture code and public key list:

```powershell
ssh-add -L | Set-Content .verification/fixture_agent.pub -Encoding ascii
scp tools/sftp_fixture_server.py .verification/fixture_agent.pub iit-ares:/home/iyildirim/projects/sshpdf/
ssh -o BatchMode=yes -o ExitOnForwardFailure=yes -L 127.0.0.1:22230:127.0.0.1:22230 iit-ares 'python3 -u /home/iyildirim/projects/sshpdf/sftp_fixture_server.py /home/iyildirim/projects/sshpdf 22230'
```

Keep that terminal running; use another terminal for the probe:

```powershell
scp iit-ares:/home/iyildirim/projects/sshpdf/fixture_known_hosts .verification/fixture_known_hosts
$env:SSHPDF_VERIFY_KNOWN_HOSTS = Join-Path (Get-Location) '.verification/fixture_known_hosts'
$env:SSHPDF_VERIFY_PORT = '22230'
cargo run --locked --manifest-path tools/ssh-verify/Cargo.toml -- fixture@127.0.0.1 /fixture.pdf --fixture-password
cargo run --locked --manifest-path tools/ssh-verify/Cargo.toml -- fixture@127.0.0.1 /fixture.pdf
```

The fixture host key is generated per run and copied over the existing verified
OpenSSH connection. The probe never accepts unknown keys or writes trust entries.
An empty trust file must fail as unknown; replacing the fixture's recorded RSA
key with a different RSA public key must fail as changed. `ssh-keygen -H -f FILE`
can hash a copy of the fixture trust file for the hashed-entry check.

For the encrypted identity test, create a disposable Ed25519 key using
`ssh-keygen -t ed25519 -N sshpdf-test-only -f .verification/encrypted_ed25519`,
append its `.pub` file to the fixture public key list, and upload that list again.
Run the probe with `--identity .verification/encrypted_ed25519
--fixture-passphrase`. The test-only password/passphrase flags are restricted to
the `fixture` user at `127.0.0.1`. Normal `--password` and encrypted-key paths use
masked terminal prompts; app authentication dialogs remain unimplemented.

Unset `SSHPDF_VERIFY_PORT` and `SSHPDF_VERIFY_KNOWN_HOSTS` before probing the real
host again. `SSHPDF_VERIFY_OUTPUT` optionally saves the downloaded bytes to a
local path; otherwise the probe retains no PDF cache.

## Original post-spike implementation boundary (historical)

The foundational native SSH/SFTP and embedded PDF rendering routes work on this
Windows machine. Proceed with the real application and its first-class Windows
CLI: `sshpdf [LOCAL_PATH | HOST_ALIAS:/absolute/remote/path.pdf]` always opens the
UI, and no arguments opens Home. Remote paths must be passed directly to SFTP.

Still required: shared document/snapshot controller, background watching and
forced verification, cancellation/generation safety, async UI credential/trust
challenges, recents, full PDF viewer controls, CLI-to-UI integration and packaging.
The probes are deliberately separate from the production application.

API references used: [russh](https://docs.rs/russh/0.65.1/russh/),
[russh-sftp](https://docs.rs/russh-sftp/3.0.1/russh_sftp/),
[Tauri binary IPC](https://v2.tauri.app/develop/calling-rust/), and
[PDF.js examples](https://github.com/mozilla/pdf.js/tree/master/examples).
