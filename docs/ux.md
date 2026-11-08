# SSHPDF UX

One document per window. Every `sshpdf` invocation starts a new window/process;
there are no tabs. Opening a file through an existing window replaces that
window's document. Home closes the current source and shows opening actions and
recents. The other preview windows continue independently.

## Entry points

| Entry                             | Result                                                        |
| --------------------------------- | ------------------------------------------------------------- |
| `sshpdf` / desktop shortcut       | A new Home window                                             |
| `sshpdf LOCAL_PATH`               | New local preview, saved view restored, watch starts          |
| `sshpdf ALIAS:/absolute/file.pdf` | New remote preview; trust/auth if needed; no browsing         |
| Home or toolbar: Open PDF         | Native PDF/all-files chooser; Cancel preserves current state  |
| Open from SSH                     | Alias/custom host → connect → browse or direct path → preview |
| Recent local file                 | Saved absolute path → preview and saved view                  |
| Recent remote file                | Current profile → auth if necessary → saved path → saved view |

CLI local relative paths resolve in the terminal's current directory. Quote paths
with spaces. Unknown keys and credentials are handled inside the graphical app.

## Window layout

```text
SSHPDF / Home      document filename             Open PDF  Open from SSH  Settings
────────────────────────────────────────────────────────────────────────────────
Outline  Find    Previous  5 / 12  Next    Zoom  Fit width  Fit page  Rotate  Colors
────────────────────────────────────────────────────────────────────────────────
Optional outline   |                   PDF pages
                   |           continuous vertical scrolling
────────────────────────────────────────────────────────────────────────────────
SSH / Local · source path                                           Watching
```

Dark chrome is the default, with Light and Follow system options. Original PDF
colors remain the default. The PDF appearance selector offers Document colors
(preserve the PDF), Dark background (dark background and light text), and Inverted
colors (invert the rendered pages; plot/image colors can be distorted). This is
saved per document, separately from the global App theme. Text is selectable; Find, outline,
page navigation, zoom and rotation are available. Only document pages receive
page-color transformations.

New documents open at Fit width with continuous vertical scrolling. Pages fill
the reading area's width without decorative borders or shadows. A small 4px gap
separates pages so page boundaries remain visible. The PDF's own page margins
are preserved. Fit width and Fit page follow
window and outline-panel resizing; an explicit percentage zoom stays fixed.
Existing per-document zoom and reading positions are restored when reopening.

## Home

Two primary cards: Open PDF and Open PDF from SSH. Recents show filename, Local or
host alias, shortened path, and date, with Remove and Clear recents controls.
The empty state explains the opening routes and shows a CLI example. Successful
rendering adds a recent; failed opens do not. No startup reconnect storm.

## SSH flow

1. Choose a named SSH config alias or Add custom host (hostname, username, port).
2. Connect using configured agent/identity keys. Missing agent access permits
   identity/password fallback. Unsupported SSH settings produce actionable errors.
3. For an unknown host, display endpoint, algorithm and SHA-256 fingerprint.
   Offer Cancel, Trust once, and Trust and remember. A changed trusted key blocks.
4. When necessary, show distinct masked account-password/private-key-passphrase
   prompts. Server keyboard-interactive prompts preserve their labels/echo rules.
   Secrets are never saved. Cancel terminates the requesting attempt.
5. Browse over SFTP: absolute path/address input, parent navigation, Refresh,
   folders first, PDF filter and Show all files. Single click selects; double
   click navigates/opens. Direct absolute file paths bypass folder selection.
6. Fetch a complete snapshot, parse/render, restore reading position and watch.
   The browser's authenticated session moves to the reader.

Permission failures retain browser navigation. An invalid file path must not
consume the browser session. CLI and recents skip directory browsing entirely.
SFTP does not implicitly expand `~` or treat punctuation as shell syntax.

## Status and recovery

The footer is one fixed-height line: source and path on the left, a colored dot
with a short status label and refresh action on the right. The path truncates
before the status. Clicking the status opens a floating, keyboard-accessible
details popover with the full diagnostic and relevant recovery actions. Outside
click or Escape dismisses it. Diagnostics never add a row or resize the PDF.

| Footer state                        | Indicator and reading behavior                                           |
| ----------------------------------- | ------------------------------------------------------------------------ |
| Opening / Connecting                | Amber; named source, Close/Home cancels                                  |
| Watching                            | Green; quiet persistent status                                           |
| Waiting for PDF                     | Amber; missing output or a changing/incomplete file, retry automatically |
| Reading PDF / Downloading           | Amber; previous preview remains usable                                   |
| Updating preview                    | Amber; frontend is preparing a candidate before replacing the preview    |
| Reconnecting                        | Amber; previous preview retained while reconnecting                      |
| Sign-in required / Verify host key  | Red; existing authentication/trust dialog requests input                 |
| Connection failed / PDF unavailable | Red; details expose the reason and recovery actions                      |
| Waiting for valid PDF               | Amber; an invalid replacement leaves the last valid canvas in place      |
| Could not display PDF               | Red; initial rendering failed and no valid preview exists                |

Routine read/download/render activity lasting under 300ms stays quiet when a
valid preview is already displayed. Initial loading, rebuild waits, and failures
are shown immediately. There is no separate update overlay or recovery row.
Local reads and SSH downloads have distinct labels; the app does not claim to
know whether the remote compiler itself is running. Backend state distinguishes
rebuild waits, file availability failures, connection failures, and invalid PDFs.

A reload restores page plus fractional in-page vertical position, zoom and
rotation. Page count reductions clamp the position. Do not jump to page 1 or blank
the reader while downloading. Each independent window preserves its own view;
shared recents remember the most recently saved view for the source.

## Keyboard and preferences

Ctrl+O opens a local file, Ctrl+F finds text, Ctrl+Plus/Minus zoom, Alt+Left returns
to the previous position after an internal PDF link, and Ctrl+W closes the
current document to Home, and Escape dismisses transient UI. Tab navigation uses
normal focusable controls. Settings expose theme, polling/verification intervals
and the PDF size cap. More frequent forced checks trade bandwidth for detection
latency. PDF page mode and reading position are per-document preferences.

Remaining UX validation includes focus trapping/return in modal flows, richer
file-browser keyboard interactions, extensive PDF accessibility testing and visual
polish on more Windows display scales.
