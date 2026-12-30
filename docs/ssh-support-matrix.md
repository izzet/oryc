# SSH support

Oryc has a built-in connection. It can also delegate to OpenSSH `ControlMaster`
sessions — natively on macOS (`--openssh`) or inside WSL on Windows (`--wsl`).

- **Built-in** is the default. Oryc reads your SSH config through `ssh -G` and
  makes the connection itself.
- **OpenSSH (`--openssh` on macOS, `--wsl` on Windows)** uses your OpenSSH client
  with `ControlMaster`. Choose it for a host with `oryc bridge add HOST --openssh`
  (macOS) or `oryc bridge add HOST --wsl` (Windows). Anything your OpenSSH setup
  supports works, once you have signed in with `oryc bridge reconnect HOST`.

## What works

| Feature                                       | Built-in     | OpenSSH (`--openssh` / `--wsl`) |
| --------------------------------------------- | ------------ | ------------------------------- |
| Host aliases, `Include`, custom user and port | Yes          | Yes                             |
| Key files, with or without a passphrase       | Yes          | Yes                             |
| SSH agent (`SSH_AUTH_SOCK` / `IdentityAgent`) | Yes          | Yes                             |
| Password and one-time codes                   | Yes, in Oryc | Yes, in the terminal            |
| `ProxyJump` and `ProxyCommand`                | No           | Yes                             |
| `HostKeyAlias`, client and host certificates  | No           | Yes                             |
| GSSAPI                                        | No           | If OpenSSH has it               |
| FIDO and security keys                        | Not tested   | Not tested                      |

A built-in connection stops with an explanation when your config needs something it
does not support. It does not connect with that setting ignored.

## Host keys

Built-in connections check your user and global `known_hosts` files, including
hashed entries and nonstandard ports, plus the keys you trusted in Oryc. A file
that uses `@revoked`, `@cert-authority`, or wildcard or negated host patterns is
refused, because Oryc cannot apply those rules.

## Algorithms

Key exchange follows the order in your SSH config, limited to what
[russh](https://docs.rs/russh) supports plus the NIST P-256, P-384 and P-521 curves.
SHA-1 key exchange is not available.

## When a connection drops

Oryc keeps the last good version on screen and reconnects with increasing delays. A
missing or half-written file does not end the session. You may be asked to sign in
again after a reconnect.

## Known gaps

These work in the code but are not covered by automated end-to-end tests: encrypted
keys and one-time codes in the Oryc window, repeated disconnects, and unusual file
names. Please [report](https://github.com/izzet/oryc/issues) a host that behaves
differently from this page.
