# SSH support matrix

Production transport: russh 0.65.1 + russh-sftp 3.0.1, pinned by root Cargo.lock.
The app uses SFTP for document access and never executes remote shell commands.

Key exchange follows the effective `KexAlgorithms` order returned by `ssh -G`,
intersected with russh's default algorithms plus `ecdh-sha2-nistp256`,
`ecdh-sha2-nistp384`, and `ecdh-sha2-nistp521`. Unsupported algorithms are skipped;
an empty intersection is rejected. SHA-1 key exchanges and `none` are not enabled.
If OpenSSH is unavailable for an explicit-user connection, russh defaults apply.
Protocol extension and strict key-exchange markers are retained independently of
the host's algorithm list. A local native SSH regression test verifies that each
NIST curve reaches password authentication with a pinned server key. A manual
probe using the production connection code also reached a remote server's password
challenge and was cancelled without submitting credentials. Actual token
authentication and PDF access still require verification in the app.

Remote rebuild races, missing files, and other server file-status errors retain
the authenticated session and last valid preview. Connection/channel failures
and request timeouts trigger reconnection, which may require authentication
again. A local native SSH/SFTP fixture verifies recovery from missing output,
changing metadata, and replacement during download with one authentication; it
also verifies that a closed transport is discarded.

| Capability                                                           | Implementation / verification                                                                                                                             |
| -------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Direct SSH alias resolution                                          | Local `ssh -G`; actual iit-ares opened and rendered in Windows app                                                                                        |
| Alias discovery                                                      | Simple named Host entries and bounded Include traversal; ssh -G resolves effective settings                                                               |
| Custom hostname/user/port                                            | Implemented; password fixture used 127.0.0.1 with nondefault port                                                                                         |
| SFTP listing/stat/read                                               | Verified on actual Linux OpenSSH and disposable Linux Paramiko fixture                                                                                    |
| Browser session handoff                                              | Verified through built app, without a second password prompt                                                                                              |
| Default/configured identity files                                    | Implemented; actual host opened using local Ed25519 identity                                                                                              |
| Encrypted private key                                                | Rust passphrase challenge implemented; decrypt/auth verified in original standalone probe; production GUI encrypted-key path not yet separately exercised |
| Windows OpenSSH agent                                                | Optional named-pipe client; original native probe verified RSA auth against Linux fixture; rejected agent identities fall back to key files               |
| Account password                                                     | Verified using masked built-app dialog and disposable Linux SSH fixture                                                                                   |
| Keyboard-interactive                                                 | Native challenge/response and echo rules implemented; production end-to-end fixture verification still pending                                            |
| Matching known host key                                              | Verified against user known_hosts on actual host                                                                                                          |
| Unknown host key                                                     | Built-app dialog fingerprint checked against fixture key obtained over trusted OpenSSH connection; explicit trust decision verified                       |
| Changed host key                                                     | Native verification blocks; negative case verified by standalone probe; production GUI negative test pending                                              |
| Hashed entries / nondefault ports                                    | Native checker used; verified together in standalone probe                                                                                                |
| User/global known_hosts                                              | Resolved from effective config, plus explicit app trust store; unreadable files fail rather than bypass checks                                            |
| Revocation/CA markers and wildcard/negated host patterns             | Conservatively reject files containing unsupported policies; never claim full OpenSSH trust-policy parity                                                 |
| ProxyJump / ProxyCommand / HostKeyAlias / configured certificates    | Explicitly rejected with explanation                                                                                                                      |
| Host certificates                                                    | Explicitly rejected                                                                                                                                       |
| GSSAPI                                                               | Explicitly unsupported                                                                                                                                    |
| FIDO/security keys, agent certificates, full IdentityAgent semantics | Not established; do not claim support                                                                                                                     |
| IdentityFile / IdentitiesOnly                                        | Native key list and agent filtering implemented; complete OpenSSH auth ordering/policy parity not established                                             |
| Unicode/space paths and symlink browsing                             | Paths passed as SFTP strings; symlink directory stat implemented; broad hostile-path integration matrix pending                                           |
| Reconnect / cancellation / backoff                                   | Implemented; fault-injection and repeated-disconnect tests still pending                                                                                  |
| Same-size/same-mtime changes                                         | Periodic bounded download/hash verification; dedicated built-app remote fixture test                                                                      |

No account passwords, private keys, user trust files or PDF contents are committed.
The literal password in the disposable fixture is test data only. Product setup
never modifies the remote account's authorized_keys or installs a service.
