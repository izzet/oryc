use crate::WindowRegistry;
use oryc_core::{Target, launch};
use sha2::{Digest, Sha256};
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::Path,
    sync::Mutex,
};
use tauri::{AppHandle, Manager, Window};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, WAIT_ABANDONED, WAIT_OBJECT_0},
        System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
        UI::WindowsAndMessaging::{
            EnumWindows, FlashWindow, GetPropW, IsIconic, IsWindowVisible, RemovePropW, SW_RESTORE,
            SetForegroundWindow, SetPropW, ShowWindowAsync,
        },
    },
    core::{BOOL, HSTRING},
};

pub const EXPLORER_OPEN: &str = "--open-from-explorer";

fn key(path: &str) -> HSTRING {
    HSTRING::from(format!(
        "Oryc.Document.{:x}",
        Sha256::digest(path.as_bytes())
    ))
}

pub fn explorer_key(argument: &str, cwd: &Path) -> Option<HSTRING> {
    let Target::Local { path } = launch::parse(argument, cwd).ok()? else {
        return None;
    };
    let normalized = std::fs::canonicalize(&path).ok();
    Some(match normalized.as_deref() {
        Some(path) => key(&path.to_string_lossy()),
        None => key(&path),
    })
}

pub struct LaunchLock(OwnedHandle);

impl LaunchLock {
    // Acquired at startup and released on the same thread when the window is registered.
    pub fn acquire(key: &HSTRING) -> Option<Self> {
        let name = HSTRING::from(format!("Local\\{key}"));
        let handle = unsafe { CreateMutexW(None, false, &name) }.ok()?;
        let owned = unsafe { OwnedHandle::from_raw_handle(handle.0) };
        match unsafe { WaitForSingleObject(handle, 10_000) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => Some(Self(owned)),
            _ => None,
        }
    }
}

impl Drop for LaunchLock {
    fn drop(&mut self) {
        let _ = unsafe { ReleaseMutex(HANDLE(self.0.as_raw_handle())) };
    }
}

pub fn focus(key: &HSTRING) -> bool {
    struct Lookup<'a> {
        key: &'a HSTRING,
        result: HWND,
    }

    unsafe extern "system" fn find(hwnd: HWND, parameter: LPARAM) -> BOOL {
        let lookup = unsafe { &mut *(parameter.0 as *mut Lookup<'_>) };
        if unsafe { !GetPropW(hwnd, lookup.key).is_invalid() } {
            lookup.result = hwnd;
            return false.into();
        }
        true.into()
    }

    let mut lookup = Lookup {
        key,
        result: HWND::default(),
    };
    unsafe {
        // EnumWindows runs the callback synchronously, so lookup remains valid throughout.
        let _ = EnumWindows(
            Some(find),
            LPARAM((&mut lookup as *mut Lookup<'_>) as isize),
        );
        let hwnd = lookup.result;
        if hwnd.is_invalid() {
            return false;
        }
        if IsWindowVisible(hwnd).as_bool() {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindowAsync(hwnd, SW_RESTORE);
            }
            if !SetForegroundWindow(hwnd).as_bool() {
                let _ = FlashWindow(hwnd, true);
            }
        }
    }
    true
}

#[derive(Default)]
pub struct Registration(Mutex<Option<HSTRING>>);

pub fn schedule(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || refresh(&handle));
}

pub fn refresh(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let Ok(hwnd) = window.hwnd() else { return };
    let next = match app
        .state::<WindowRegistry>()
        .get(crate::MAIN_WINDOW)
        .ok()
        .and_then(|session| session.service.current_document())
        .map(|doc| doc.target)
    {
        Some(Target::Local { path }) => Some(key(&path)),
        _ => None,
    };
    let state = app.state::<Registration>();
    let mut previous = state.0.lock().unwrap();
    if *previous == next {
        return;
    }
    if let Some(old) = previous.take() {
        let _ = unsafe { RemovePropW(hwnd, &old) };
    }
    if let Some(key) = next {
        // The property only marks this window. The handle does not own a resource.
        match unsafe { SetPropW(hwnd, &key, Some(HANDLE(std::ptr::dangling_mut()))) } {
            Ok(()) => *previous = Some(key),
            Err(error) => eprintln!("Could not register the open document window: {error}"),
        }
    }
}

pub fn clear(window: &Window) {
    if let (Some(state), Ok(hwnd)) = (window.try_state::<Registration>(), window.hwnd())
        && let Some(key) = state.0.lock().unwrap().take()
    {
        let _ = unsafe { RemovePropW(hwnd, &key) };
    }
}
