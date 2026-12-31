#[cfg(feature = "backend")]
pub mod app;
#[cfg(feature = "backend")]
pub mod auth;
pub mod bridge;
#[cfg(feature = "backend")]
mod cache;
pub mod comments;
pub mod control;
pub mod coverage;
#[cfg(feature = "backend")]
mod failure;
pub mod launch;
pub mod model;
pub mod paths;
#[cfg(feature = "backend")]
pub mod persistence;
pub(crate) mod platform;
pub mod programs;
#[cfg(feature = "backend")]
pub mod ssh;
#[cfg(feature = "backend")]
pub use app::App;
pub use model::*;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GIT_SHA: &str = env!("ORYC_GIT_SHA");
pub const GIT_DIRTY: bool = matches!(env!("ORYC_GIT_DIRTY").as_bytes(), b"true");
pub const BUILD_DATE: &str = env!("ORYC_BUILD_DATE");

pub fn build_version() -> String {
    if GIT_SHA.is_empty() {
        return VERSION.to_owned();
    }
    let dirty = if GIT_DIRTY { "-dirty" } else { "" };
    if BUILD_DATE.is_empty() {
        format!("{VERSION} ({GIT_SHA}{dirty})")
    } else {
        format!("{VERSION} ({GIT_SHA}{dirty}, {BUILD_DATE})")
    }
}

#[cfg(test)]
mod build_info_tests {
    use super::*;

    #[test]
    fn build_version_starts_with_package_version() {
        let display = build_version();
        assert!(
            display.starts_with(VERSION),
            "expected build_version '{display}' to start with '{VERSION}'"
        );
    }
}
