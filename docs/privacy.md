# Privacy policy

Last updated: December 2026

Oryc is a desktop app for reading and commenting on files. It has no account, cloud
service, analytics or telemetry, and **the developer receives none of your data**.

## What Oryc reads

- The files you open, and the files a Markdown document links to inside its folder
  or the folder you name.
- For files on another machine, your SSH configuration, known hosts, keys and SSH
  agent, to sign in the way OpenSSH would. Passwords and key passphrases are used
  for one connection and never saved.

## What Oryc connects to

- **The hosts you open files from**, over SSH.
- **The hosts you add to the [bridge](security.md#the-bridge)**, over SSH, and, if
  [Herdr](https://herdr.dev) is installed, the machines enabled in Herdr. The bridge
  writes two files in your home directory on each of those hosts. It starts when you
  add a host or open Oryc, not when you sign in.
- **Links you click** in a document open in your browser.

Nothing is sent to the developer or to any other third party. Oryc shows its window
with the system's web view: on Windows, Microsoft Edge WebView2, which is covered by
[Microsoft's privacy statement](https://privacy.microsoft.com/privacystatement); on
macOS, WebKit, which is covered by
[Apple's privacy policy](https://www.apple.com/legal/privacy/); and on Linux, the
WebKitGTK that your distribution provides.

## Coding agents

A coding agent you use can read and answer your comments through the `oryc`
command. What that agent sends to its own service is covered by its privacy policy,
not this one.

## What Oryc stores on your computer

Settings, recent files, trusted host keys, bridge hosts and comments are kept in
the `.oryc` folder in your user profile (`~/.oryc` on macOS and Linux). Temporary
copies of open documents, locks and the bridge log are kept in your local app data on
Windows, in `~/Library/Application Support/Oryc` on macOS and in `~/.local/share/Oryc`
on Linux. On Linux, the web view keeps its own data in
`~/.local/share/app.oryc.desktop`. None of it is uploaded.

## Your choices

- Stop the bridge with `oryc bridge stop`. It starts again when you next open Oryc if
  it still has a host.
- Remove a host with `oryc bridge remove HOST`, and stop connecting to Herdr's
  machines with `oryc bridge herdr-sync off`.
- On Windows, uninstall Oryc to remove the app and its temporary files. On macOS,
  run `oryc bridge stop`, move Oryc to the Trash and delete
  `~/Library/Application Support/Oryc`. On Linux, run `oryc bridge stop` and
  `sudo apt remove oryc`, then delete `~/.local/share/Oryc` and
  `~/.local/share/app.oryc.desktop`.
- Delete the `.oryc` folder to remove what Oryc kept.

## This website

oryc.app is separate from the app. It uses Cloudflare Web Analytics to count
visits, without cookies.

## Changes and contact

Changes to this policy are published on this page with a new date. The source code
is public at [github.com/izzet/oryc](https://github.com/izzet/oryc). Ask questions
or raise concerns in an [issue](https://github.com/izzet/oryc/issues).
