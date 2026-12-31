#[cfg(not(any(windows, target_os = "macos")))]
mod linux;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(not(any(windows, target_os = "macos")))]
pub use linux::*;
#[cfg(target_os = "macos")]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;
