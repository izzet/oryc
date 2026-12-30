// Only the desktop backend needs anything from the other platforms.
#[cfg(all(feature = "backend", not(any(windows, target_os = "macos"))))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

#[cfg(all(feature = "backend", not(any(windows, target_os = "macos"))))]
pub use linux::*;
#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(windows)]
pub use windows::*;
