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
  starts when you sign in and writes two files in your home directory on each of
  those hosts.
- **Links you click** in a document open in your browser.

Nothing is sent to the developer or to any other third party. Oryc shows its window
with Microsoft Edge WebView2, which is covered by
[Microsoft's privacy statement](https://privacy.microsoft.com/privacystatement).

## Coding agents

A coding agent you use can read and answer your comments through the `oryc`
command. What that agent sends to its own service is covered by its privacy policy,
not this one.

## What Oryc stores on your computer

Settings, recent files, trusted host keys, bridge hosts and comments are kept in
the `.oryc` folder in your user profile. Temporary copies of open documents, locks
and the bridge log are kept in your local app data. None of it is uploaded.

## Your choices

- Turn off the bridge at sign-in in Windows Settings under **Apps**, then
  **Startup**.
- Remove a host with `oryc bridge remove HOST`, and stop connecting to Herdr's
  machines with `oryc bridge herdr-sync off`.
- Uninstall Oryc to remove the app and its temporary files, and delete the `.oryc`
  folder to remove what it kept.

## This website

oryc.app is separate from the app. It uses Cloudflare Web Analytics to count
visits, without cookies.

## Changes and contact

Changes to this policy are published on this page with a new date. The source code
is public at [github.com/izzet/oryc](https://github.com/izzet/oryc). Ask questions
or raise concerns in an [issue](https://github.com/izzet/oryc/issues).
