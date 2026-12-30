//! SSH tests. They sit inside `src` to reach the private parts of the client.
mod connect;
pub(crate) mod fixture;

use crate::ssh::*;
use russh::{MethodSet, server};

#[test]
fn file_errors_do_not_require_reauthentication() {
    use russh_sftp::{
        client::error::Error as SftpError,
        protocol::{Status, StatusCode},
    };
    for code in [
        StatusCode::NoSuchFile,
        StatusCode::PermissionDenied,
        StatusCode::Failure,
    ] {
        let error = anyhow::Error::new(SftpError::Status(Status {
            id: 1,
            status_code: code,
            error_message: "fixture".into(),
            language_tag: "en".into(),
        }))
        .context("remote stat failed");
        assert!(!transport_failure(&error));
    }
    assert!(!transport_failure(&anyhow::anyhow!(
        "File changed during transfer"
    )));
    assert!(!transport_failure(&anyhow::anyhow!(
        "Waiting for the rebuild to settle"
    )));
    assert!(transport_failure(&anyhow::Error::new(SftpError::Timeout)));
    assert!(transport_failure(&anyhow::Error::new(std::io::Error::new(
        std::io::ErrorKind::ConnectionReset,
        "fixture disconnected",
    ))));
    assert!(transport_failure(&anyhow::Error::new(
        std::io::Error::other(SftpError::IO("closed".into()))
    )));
}

#[test]
fn configured_kex_order_and_exclusions_are_preserved() {
    let selected = key_exchanges(Some(
        "ecdh-sha2-nistp384,unknown,curve25519-sha256,ecdh-sha2-nistp384,diffie-hellman-group1-sha1,none",
    ))
    .unwrap();
    assert_eq!(&selected[..2], &[kex::ECDH_SHA2_NISTP384, kex::CURVE25519]);
    assert_eq!(selected.len(), 6);
    assert!(selected.contains(&kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT));
    assert!(selected.contains(&kex::EXTENSION_SUPPORT_AS_CLIENT));
    assert!(!selected.contains(&kex::ECDH_SHA2_NISTP256));
    assert!(key_exchanges(Some("diffie-hellman-group1-sha1,none,unknown")).is_err());
    assert!(key_exchanges(Some("")).is_err());
    assert_eq!(
        key_exchanges(None).unwrap(),
        russh::Preferred::default().kex.as_ref()
    );
}

struct PasswordServer;

impl server::Handler for PasswordServer {
    type Error = russh::Error;

    async fn auth_none(&mut self, _user: &str) -> Result<server::Auth, Self::Error> {
        Ok(server::Auth::Reject {
            proceed_with_methods: Some(MethodSet::from(&[MethodKind::Password][..])),
            partial_success: false,
        })
    }
}

struct PinnedServerKey(keys::PublicKey);

impl client::Handler for PinnedServerKey {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        Ok(key.certificate().is_none() && key.public_key() == self.0)
    }
}

#[tokio::test]
async fn nist_ecdh_servers_reach_password_authentication() {
    tokio::time::timeout(Duration::from_secs(30), async {
        for algorithm in [
            kex::ECDH_SHA2_NISTP256,
            kex::ECDH_SHA2_NISTP384,
            kex::ECDH_SHA2_NISTP521,
        ] {
            let key = keys::PrivateKey::random(&mut rand::rng(), keys::Algorithm::Ed25519)
                .unwrap();
            let pinned = PinnedServerKey(key.public_key().clone());
            let options = server::Config {
                keys: vec![key],
                preferred: russh::Preferred {
                    kex: Cow::Owned(vec![algorithm]),
                    ..Default::default()
                },
                auth_rejection_time: Duration::from_millis(1),
                auth_rejection_time_initial: Some(Duration::from_millis(1)),
                ..Default::default()
            };
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let fixture = tokio::spawn(async move {
                let (socket, _) = listener.accept().await.unwrap();
                let session = server::run_stream(Arc::new(options), socket, PasswordServer)
                    .await
                    .unwrap();
                session.await.unwrap();
            });
            let exchanges = key_exchanges(Some(
                "curve25519-sha256,ecdh-sha2-nistp256,ecdh-sha2-nistp384,ecdh-sha2-nistp521,diffie-hellman-group14-sha256",
            ))
            .unwrap();
            let mut connection = client::connect(
                Arc::new(client_options(exchanges)),
                address,
                pinned,
            )
            .await
            .unwrap();
            let client::AuthResult::Failure { remaining_methods, .. } =
                connection.authenticate_none("fixture").await.unwrap()
            else {
                panic!("expected password authentication after {algorithm:?}");
            };
            assert!(remaining_methods.contains(&MethodKind::Password));
            connection
                .disconnect(russh::Disconnect::ByApplication, "test complete", "en")
                .await
                .unwrap();
            fixture.await.unwrap();
        }
    })
    .await
    .expect("local SSH negotiation timed out");
}
