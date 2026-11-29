use std::fmt;

/// A file changed or is incomplete while its producer is rebuilding it.
#[derive(Debug)]
pub(crate) struct PendingFile(pub &'static str);

impl fmt::Display for PendingFile {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}
impl std::error::Error for PendingFile {}

pub(crate) fn is_pending(error: &anyhow::Error) -> bool {
    use russh_sftp::{client::error::Error as SftpError, protocol::StatusCode};
    error.chain().any(|cause| {
        cause.is::<PendingFile>()
            || cause
                .downcast_ref::<std::io::Error>()
                .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
            || matches!(cause.downcast_ref::<SftpError>(),
                Some(SftpError::Status(status)) if status.status_code == StatusCode::NoSuchFile)
    })
}
