# Using Oryc

Oryc opens PDFs, images and Markdown files from your computer or an SSH host, and
updates them when the file changes.

## Open a file

From a terminal:

```sh
oryc
oryc papers/main.pdf
oryc devbox:/home/alice/paper/main.pdf
oryc --remote devbox "/home/alice/papers with spaces/main.pdf"
```

`oryc` on its own opens Home, where you can open a file, connect over SSH, or
return to a recent file. You can also drop a file on the window, or use **Open
with** in your file manager.

`devbox` stands for a host alias from your SSH config. Remote paths must be
absolute. Oryc does not expand `~`.

Each file gets its own window. Opening the same file again brings its window
forward. Add `--id NAME` to give a window a name you can use in other commands.

## The window

The logo at the left of the toolbar opens a menu with **Home**, **Open file**,
**Open from SSH** and **Settings**. **File** holds saving, printing and exporting,
and **View** holds display choices. Click the zoom percentage for the fit options.

The bar at the bottom has an on/off switch for the open file: **Night mode**
for PDFs, **Wide** for Markdown and **Crosshair** for images. The crosshair stays
off until you turn it on.

Side panels (the outline, comments and the image inspector) resize when you drag
their inner edge. Double-click the edge to reset the width.

## Live reload

Oryc watches the original file. When it changes, Oryc loads the new version in
the background and swaps it in once it renders. Your page, zoom and scroll
position stay put. If a build fails or a file is only half written, the last good
version stays on screen.

Remote files are checked every second for a new size or time, and every 15 seconds
by content. You can change both in Settings. Checking more often uses more
bandwidth.

The status at the bottom right shows whether Oryc is watching, updating or
reconnecting. Click it for details.

## PDFs

- **Outline** and **Find** open from the toolbar. Text can be selected.
- Hover over a linked numeric citation to read the reference without leaving the
  page. For a group such as `[1–8]`, the preview steps through each entry.
- After following an internal link, **Back** returns you to where you were.
- Choose **Document colors**, **Night mode** or **High contrast** under **View**.
  Night mode is light gray text on dark gray; High contrast is white on black.
  Both change the colors in figures. The choice applies to every PDF until you
  change it.

## Images

PNG, JPEG, WebP and SVG images open at 1:1 if they fit, and are otherwise scaled to the
window.

| Action                    | How                      |
| ------------------------- | ------------------------ |
| Zoom                      | `Ctrl` + wheel           |
| Pan                       | `Space` + drag           |
| Pin a pixel's color       | Click                    |
| Measure or select         | Right-drag               |
| Copy a selection or pixel | Right-click for the menu |

**Inspector** shows the image size, the pixel under the pointer, your selection
and recent colors.

An SVG stays sharp at every zoom. Positions and 1:1 use the size the file gives itself, in
pixels, or its `viewBox` if it gives none. A transparent background is shown in white.
Scripts in an SVG do not run, and it cannot load other files.

### Mermaid files

A `.mmd` or `.mermaid` file opens as a picture of its diagram, drawn without a network
connection. If a change has a mistake, the last good drawing stays and the status
shows the line, as in **Error on line 6**. Mermaid names the line where it got stuck, so
the mistake can be just before it.

Comments mark an area of the drawing. They stay where they are when a change moves the
boxes.

## Markdown

Switch between **Preview** and **Source** in the toolbar, and between **Standard**
and **Wide** under **View**.
Code blocks are highlighted, and Mermaid diagrams are drawn without a network
connection. **Select** on a code block highlights every match of the text you
select in it.

Images and links are resolved relative to the document. To reach files outside
its folder, such as `../assets`, pass the project folder:

```sh
oryc devbox:/project/docs/report.md --root /project
```

**File** > **Export PDF** saves the preview as a PDF. The same works from a terminal, without
opening a window:

```sh
oryc export docs/notes.md -o notes.pdf
```

## Comments

You can comment on text or a box in a PDF, a region of an image, or text in
Markdown. Comments stay on your computer in `~/.oryc/comments`; the document
itself is not changed. Coding agents can read and answer them. See
[Oryc with coding agents](agents.md).

A comment on PDF text stays with its words. When the file is rebuilt, Oryc finds
them again, even on another page. If they were changed, the comment says **Text
not found**. If they appear more than once and the surrounding text does not
settle which is meant, it says how many places were found. Neither case highlights
anything, and your comment is kept as you wrote it. A box comment has no words to
follow, so it stays where you drew it.

You can point a comment somewhere else. With the Comments panel open, click the
comment, select the new text (or drag a region on an image), and choose **Move c1
here**. Agents do the same with `oryc comment move` after rewriting what you
commented on. A moved comment says who moved it and shows the original quote
beside the new one; what you wrote does not change.

## Keyboard shortcuts

On macOS, use `⌘` in place of `Ctrl`, `⌥` in place of `Alt`, and `⌃⌘F` in place of `F11`.

| Shortcut                       | Action                                      |
| ------------------------------ | ------------------------------------------- |
| `Ctrl+O` (`⌘O`)                | Open a local file                           |
| `Ctrl+W` (`⌘W`)                | Close the document and return Home          |
| `Ctrl+F` (`⌘F`)                | Find (PDF and Markdown)                     |
| `Ctrl+B` (`⌘B`)                | Show or hide the outline (PDF and Markdown) |
| `Alt+C` (`⌥C`)                 | Show or hide comments                       |
| `Ctrl+P` (`⌘P`)                | Print                                       |
| `Ctrl+Shift+P` (`⇧⌘P`)         | Export Markdown to PDF                      |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Zoom in, out or reset                       |
| `Alt+Left` (`⌥←`)              | Go back after following a link in a PDF     |
| `F11` (`⌃⌘F`)                  | Fullscreen (images)                         |
