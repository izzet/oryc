# Testing

[Tooling](tooling.md) lists the everyday commands. This page explains what each suite
covers, and what none of them do.

## Fast checks

`pnpm validate` runs formatting, lint, type checks, the core Rust tests, and the
citation and comment tests. It needs no SSH host. The core tests start a small SSH
server on the loopback address to cover sign-in, reconnects and files that change
during a download.

## The built app

`pnpm e2e` builds the desktop app and drives it from the inside through a test
harness. It runs on Windows today. It covers:

- opening, replacing and rejecting PDFs while keeping the reading position
- status messages during rebuilds and failures
- citation previews and internal links
- image zoom, pixel colors, selection and copying
- Markdown preview, search, images, diagrams, export and links
- comments, windows opened from the command line, and recent files

The test hooks are compiled only with the `e2e` feature and need a test folder in the
environment, so normal builds do not contain them. Reports go to `.verification/e2e/`.
Set `ORYC_E2E_DIR` to use another folder.

## A real SSH host

`pnpm e2e --remote` opens a PDF over SFTP and replaces it with one of the same size and
time. Set `ORYC_E2E_REMOTE_HOST` to an SSH alias and `ORYC_E2E_REMOTE_DIR` to a folder
on that host first. The test overwrites only its own files in that folder.

CI never runs it.

## Not covered

- appearance and accessibility, which need a person
- installing and uninstalling on a clean computer
- encrypted keys and one-time codes entered in the Oryc window
- repeated network failures
- very large documents
- the bridge against a real remote host

If you change one of these areas, try it by hand and say so in the pull request.

## Early prototypes

`tools/ssh-verify` and `tools/viewer-verify` tested the SSH and PDF approach before the
app existed. They are not part of the product and are kept for reference.
