//! Per-user desktop command exchange. OS file locks distinguish live windows
//! and waiting clients from entries left behind by a crashed process.
use crate::{DocumentFormat, DocumentStatus, Target};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io::Write,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use tempfile::{NamedTempFile, TempDir};
use uuid::Uuid;

const LEASE: &str = "lease";
const DOCUMENT: &str = "document.json";
const REQUEST: &str = "request.json";
const REPLY: &str = "reply.json";
const PENDING: &str = "request-";
const APP_HOST: &str = "app";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum AppAction {
    OpenWindow {
        id: String,
        target: Target,
        root: Option<String>,
        #[serde(default)]
        hidden: bool,
        #[serde(default)]
        e2e_child: bool,
    },
    NewBlankWindow,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OpenRequest {
    pub id: String,
    pub target: Target,
    pub root: Option<String>,
    pub reply: String,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OpenDocument {
    pub id: String,
    pub target: Target,
}

#[derive(Debug)]
pub struct IdInUseError(pub String);

impl std::fmt::Display for IdInUseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Oryc ID '{}' is already in use", self.0)
    }
}

impl std::error::Error for IdInUseError {}

#[derive(Debug, Serialize, Deserialize)]
pub struct Inspection {
    pub id: String,
    pub target: Target,
    pub format: DocumentFormat,
    pub status: DocumentStatus,
    pub detail: String,
    pub ready: bool,
    pub rendered_revision: Option<u64>,
    pub rendered: Option<Rendered>,
    #[serde(default)]
    pub open_comments: usize,
}

#[derive(Serialize, Deserialize)]
struct RegisteredDocument {
    #[serde(flatten)]
    document: OpenDocument,
    document_id: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rectangle {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Anchor {
    Image { rect: Rectangle },
    Pdf { page: u32, rect: Option<Rectangle> },
    Markdown { heading: String },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Rendered {
    Image { size: Size },
    Pdf { pages: u32 },
    Markdown { headings: Vec<String> },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Annotation {
    pub anchor: Anchor,
    pub message: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Highlight {
    pub token: String,
    #[serde(flatten)]
    pub annotation: Annotation,
}

#[derive(Clone, Debug, Serialize)]
pub struct Navigation {
    pub token: String,
    pub anchor: Anchor,
}

impl Annotation {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.message
                .as_ref()
                .is_none_or(|message| message.len() <= 1000),
            "Annotation messages must be at most 1000 bytes"
        );
        self.anchor.validate()
    }
}

impl Rectangle {
    fn fits(&self, size: Size) -> bool {
        self.width > 0
            && self.height > 0
            && self
                .x
                .checked_add(self.width)
                .is_some_and(|right| right <= size.width)
            && self
                .y
                .checked_add(self.height)
                .is_some_and(|bottom| bottom <= size.height)
    }
}

impl Anchor {
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Image { rect } => ensure!(
                rect.width > 0 && rect.height > 0,
                "Rectangle dimensions must be positive"
            ),
            Self::Pdf { page, rect } => {
                ensure!(*page > 0, "PDF pages start at 1");
                ensure!(
                    rect.as_ref().is_none_or(|rect| rect.fits(Size {
                        width: 100,
                        height: 100
                    })),
                    "Use a rectangle inside the PDF page (0–100 percent)"
                );
            }
            Self::Markdown { heading } => ensure!(
                !heading.trim().is_empty(),
                "Provide the visible Markdown heading text"
            ),
        }
        Ok(())
    }

    pub fn validate_rendered(&self, rendered: &Rendered) -> Result<()> {
        match (self, rendered) {
            (Self::Image { rect }, Rendered::Image { size }) => ensure!(
                rect.fits(*size),
                "The annotation rectangle is outside the image ({} × {} px)",
                size.width,
                size.height
            ),
            (Self::Pdf { page, .. }, Rendered::Pdf { pages }) => {
                ensure!(page <= pages, "The PDF has {pages} pages")
            }
            (Self::Markdown { heading }, Rendered::Markdown { headings }) => {
                let count = headings.iter().filter(|text| *text == heading).count();
                ensure!(count > 0, "No Markdown heading matches '{heading}'");
                ensure!(
                    count == 1,
                    "More than one Markdown heading matches '{heading}'"
                );
            }
            _ => anyhow::bail!("The supplied anchor does not match the document format"),
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
pub struct Request {
    pub id: String,
    pub document_id: String,
    #[serde(flatten)]
    pub action: Action,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    Open {
        target: Target,
        root: Option<String>,
    },
    Annotate {
        annotation: Annotation,
    },
    ClearAnnotation,
    Show {
        anchor: Anchor,
    },
    Inspect,
    RefreshComments,
    Wait {
        timeout_seconds: u64,
    },
    ExportPdf {
        destination: String,
        timeout_seconds: u64,
    },
    Focus,
    Close,
}

pub enum Delivery {
    Pending,
    Done,
    Inspection(Inspection),
    AfterReply(Box<dyn FnOnce()>),
}

pub fn ephemeral_id(prefix: &str) -> String {
    let raw = Uuid::new_v4().simple().to_string();
    format!("{prefix}-{}", &raw[..12])
}

pub fn validate_id(id: &str) -> Result<()> {
    ensure!(
        (1..=64).contains(&id.len())
            && id.as_bytes()[0].is_ascii_alphanumeric()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "Use an ID of 1–64 ASCII letters, numbers, hyphens, or underscores, starting with a letter or number"
    );
    Ok(())
}

pub fn directory(config: &Path) -> PathBuf {
    config.join("control-v1")
}

fn new_lock(path: &Path) -> Result<File> {
    Ok(OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?)
}

fn scan_lock(root: &Path) -> Result<File> {
    fs::create_dir_all(root)?;
    let lock = new_lock(&root.join("registry.lock"))?;
    lock.lock()?;
    Ok(lock)
}

fn write(path: &Path, value: &impl Serialize) -> Result<()> {
    let mut file = NamedTempFile::new_in(path.parent().context("Missing reply directory")?)?;
    serde_json::to_writer(&mut file, value)?;
    file.flush()?;
    file.persist(path)?;
    Ok(())
}

fn read_optional<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match File::open(path) {
        Ok(file) => Ok(Some(serde_json::from_reader(file)?)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn live(path: &Path) -> Result<bool> {
    let lease = match OpenOptions::new()
        .read(true)
        .write(true)
        .open(path.join(LEASE))
    {
        Ok(lease) => lease,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    match lease.try_lock() {
        Ok(()) => Ok(false),
        Err(TryLockError::WouldBlock) => Ok(true),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

fn windows(root: &Path) -> Result<Vec<(PathBuf, RegisteredDocument)>> {
    let mut documents = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        if Uuid::parse_str(&name.to_string_lossy()).is_err() || !entry.file_type()?.is_dir() {
            continue;
        }
        let path = entry.path();
        if live(&path)? {
            if let Some(document) = read_optional(&path.join(DOCUMENT))? {
                documents.push((path, document));
            }
        } else {
            let _ = fs::remove_dir_all(path);
        }
    }
    Ok(documents)
}

pub fn list(root: &Path) -> Result<Vec<OpenDocument>> {
    let _lock = scan_lock(root)?;
    let mut documents: Vec<_> = windows(root)?
        .into_iter()
        .map(|(_, row)| row.document)
        .collect();
    documents.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(documents)
}

pub struct Window {
    path: PathBuf,
    lease: File,
}

/// Keeps a [`Window::watch_requests`] or [`AppHost::watch_requests`] subscription alive until dropped.
///
/// Linux polls instead: inotify can miss a request written into a folder created
/// a moment earlier, before the watch on that folder exists.
#[cfg(all(any(windows, target_os = "macos"), feature = "backend"))]
pub struct RequestWatcher {
    _watcher: notify::RecommendedWatcher,
}

#[cfg(all(any(windows, target_os = "macos"), feature = "backend"))]
fn watch_request_directory(
    path: &Path,
    wake: impl Fn() + Send + 'static,
) -> Result<RequestWatcher> {
    use notify::Watcher;
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // A watcher error may hide a request, so it wakes too.
        let relevant = match &event {
            Ok(event) => announces_request(event),
            Err(_) => true,
        };
        if relevant {
            wake();
        }
    })?;
    watcher.watch(path, notify::RecursiveMode::Recursive)?;
    Ok(RequestWatcher { _watcher: watcher })
}

impl Window {
    pub fn register(root: &Path) -> Result<Self> {
        let _lock = scan_lock(root)?;
        let path = root.join(Uuid::new_v4().to_string());
        fs::create_dir(&path)?;
        let lease = new_lock(&path.join(LEASE))?;
        lease.lock()?;
        Ok(Self { path, lease })
    }

    pub fn publish(&self, document: OpenDocument, document_id: &str) -> Result<()> {
        let root = self.path.parent().context("Missing control directory")?;
        let _lock = scan_lock(root)?;
        if windows(root)?
            .iter()
            .any(|(path, row)| *path != self.path && row.document.id == document.id)
        {
            return Err(IdInUseError(document.id).into());
        }
        write(
            &self.path.join(DOCUMENT),
            &RegisteredDocument {
                document,
                document_id: document_id.into(),
            },
        )
    }

    pub fn clear(&self) -> Result<()> {
        let root = self.path.parent().context("Missing control directory")?;
        let _lock = scan_lock(root)?;
        match fs::remove_file(self.path.join(DOCUMENT)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    /// Calls `wake` when a client publishes a request for this window, so it can
    /// be handled without waiting for the next poll. Notifications are
    /// best-effort (an overflowing event buffer drops them silently), so keep
    /// polling `handle_requests` as a fallback.
    ///
    /// Supported on Windows (ReadDirectoryChangesW) and macOS (FSEvents), both
    /// of which report files written inside newly created request subfolders.
    #[cfg(all(any(windows, target_os = "macos"), feature = "backend"))]
    pub fn watch_requests(&self, wake: impl Fn() + Send + 'static) -> Result<RequestWatcher> {
        watch_request_directory(&self.path, wake)
    }

    pub fn handle_requests(
        &self,
        mut handle: impl FnMut(Request) -> Result<Delivery>,
    ) -> Result<()> {
        for entry in fs::read_dir(&self.path)? {
            let entry = entry?;
            if !pending_name(&entry.file_name().to_string_lossy()) || !entry.file_type()?.is_dir() {
                continue;
            }
            let path = entry.path();
            // Pending requests are published only after their lease is held.
            let Some(request) = read_optional(&path.join(REQUEST))? else {
                continue;
            };
            if !live(&path)? {
                let _ = fs::remove_dir_all(path);
            } else {
                let (result, after_reply) = match handle(request) {
                    Ok(Delivery::Pending) => continue,
                    Ok(Delivery::Done) => (Ok(None), None),
                    Ok(Delivery::Inspection(state)) => (Ok(Some(state)), None),
                    Ok(Delivery::AfterReply(action)) => (Ok(None), Some(action)),
                    Err(error) => (Err(error.to_string()), None),
                };
                // Consume the request even if the client exits before receiving the reply.
                let _ = fs::remove_file(path.join(REQUEST));
                if write(&path.join(REPLY), &result).is_ok()
                    && let Some(action) = after_reply
                {
                    // Closing the window can remove its request directory.
                    let deadline = Instant::now() + Duration::from_secs(1);
                    while Instant::now() < deadline && live(&path).unwrap_or(false) {
                        thread::sleep(Duration::from_millis(10));
                    }
                    action();
                }
            }
        }
        Ok(())
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        if let Some(root) = self.path.parent()
            && let Ok(_lock) = scan_lock(root)
        {
            let _ = self.lease.unlock();
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

/// App-level single-instance host used on platforms where one desktop process
/// manages multiple document windows (such as macOS).
pub struct AppHost {
    path: PathBuf,
    lease: File,
}

impl AppHost {
    pub fn register(root: &Path) -> Result<Option<Self>> {
        let _lock = scan_lock(root)?;
        let path = root.join(APP_HOST);
        fs::create_dir_all(&path)?;
        let lease = new_lock(&path.join(LEASE))?;
        match lease.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
        // Clean up any stale pending request directories from a previous crash.
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            if pending_name(&entry.file_name().to_string_lossy())
                && entry.file_type()?.is_dir()
                && !live(&entry.path())?
            {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        Ok(Some(Self { path, lease }))
    }

    pub fn is_running(root: &Path) -> Result<bool> {
        let _lock = scan_lock(root)?;
        live(&root.join(APP_HOST))
    }

    #[cfg(all(any(windows, target_os = "macos"), feature = "backend"))]
    pub fn watch_requests(&self, wake: impl Fn() + Send + 'static) -> Result<RequestWatcher> {
        watch_request_directory(&self.path, wake)
    }

    pub fn handle_requests(&self, mut handle: impl FnMut(AppAction) -> Result<()>) -> Result<()> {
        for entry in fs::read_dir(&self.path)? {
            let entry = entry?;
            if !pending_name(&entry.file_name().to_string_lossy()) || !entry.file_type()?.is_dir() {
                continue;
            }
            let path = entry.path();
            let Some(action) = read_optional::<AppAction>(&path.join(REQUEST))? else {
                continue;
            };
            if !live(&path)? {
                let _ = fs::remove_dir_all(path);
            } else {
                let result = handle(action).map_err(|error| error.to_string());
                let _ = fs::remove_file(path.join(REQUEST));
                let _ = write(&path.join(REPLY), &result);
            }
        }
        Ok(())
    }
}

impl Drop for AppHost {
    fn drop(&mut self) {
        if let Some(root) = self.path.parent()
            && let Ok(_lock) = scan_lock(root)
        {
            let _ = self.lease.unlock();
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

/// Sends an app-level request to the running desktop host. Returns `Ok(false)`
/// when no app host is currently running so the caller can spawn one.
pub fn send_app(root: &Path, action: AppAction) -> Result<bool> {
    let pending = {
        let _lock = scan_lock(root)?;
        let path = root.join(APP_HOST);
        if !live(&path)? {
            return Ok(false);
        }
        let pending = Pending::new(&path)?;
        write(&pending.path.path().join(REQUEST), &action)?;
        pending
    };
    let (): () = pending.wait(
        Duration::from_secs(30),
        "Timed out waiting for Oryc to open the window",
        || Ok(()),
    )?;
    Ok(true)
}

pub struct Pending {
    _lease: File,
    path: TempDir,
}

impl Pending {
    fn new(parent: &Path) -> Result<Self> {
        fs::create_dir_all(parent)?;
        let path = tempfile::Builder::new()
            .prefix(PENDING)
            .rand_bytes(24)
            .tempdir_in(parent)?;
        let lease = new_lock(&path.path().join(LEASE))?;
        lease.lock()?;
        Ok(Self {
            _lease: lease,
            path,
        })
    }

    pub fn name(&self) -> Result<String> {
        Ok(self
            .path
            .path()
            .file_name()
            .context("Missing request ID")?
            .to_string_lossy()
            .into())
    }

    pub fn wait_for_open(&self, mut desktop: std::process::Child) -> Result<()> {
        self.wait(
            Duration::from_secs(30),
            "Timed out waiting for the Oryc desktop to acknowledge the open request",
            || {
                if let Some(status) = desktop.try_wait()? {
                    // The single-instance launcher can exit after forwarding to a live window.
                    ensure!(
                        status.success(),
                        "Oryc desktop exited before acknowledging the open request ({status})"
                    );
                }
                Ok(())
            },
        )
    }

    fn wait<T: DeserializeOwned>(
        &self,
        timeout: Duration,
        timeout_message: &str,
        mut check: impl FnMut() -> Result<()>,
    ) -> Result<T> {
        let deadline = Instant::now() + timeout;
        let reply = self.path.path().join(REPLY);
        let mut delay = REPLY_POLL_MIN;
        loop {
            let status = check();
            if let Some(result) = read_optional::<Result<T, String>>(&reply)? {
                return result.map_err(anyhow::Error::msg);
            }
            ensure!(self.path.path().is_dir(), "The Oryc request was closed");
            status?;
            ensure!(Instant::now() < deadline, "{timeout_message}");
            thread::sleep(delay);
            delay = next_reply_poll(delay);
        }
    }
}

/// Replies usually arrive within a few milliseconds, so poll quickly at first
/// and back off to the steady interval for slow operations such as `inspect --wait`.
const REPLY_POLL_MIN: Duration = Duration::from_millis(1);
const REPLY_POLL_MAX: Duration = Duration::from_millis(40);

fn next_reply_poll(delay: Duration) -> Duration {
    (delay * 2).min(REPLY_POLL_MAX)
}

/// One request produces about two dozen file events (its folder, lease, temp
/// files, reply and cleanup); only `request.json` appearing means new work.
#[cfg(all(any(windows, target_os = "macos"), feature = "backend"))]
fn announces_request(event: &notify::Event) -> bool {
    !event.kind.is_remove()
        && !event.kind.is_access()
        && event
            .paths
            .iter()
            .any(|path| path.file_name().is_some_and(|name| name == REQUEST))
}

fn pending_name(name: &str) -> bool {
    name.strip_prefix(PENDING).is_some_and(|suffix| {
        suffix.len() == 24 && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

pub fn begin_open(root: &Path) -> Result<Pending> {
    let _lock = scan_lock(root)?;
    let parent = root.join("opens");
    fs::create_dir_all(&parent)?;
    for entry in fs::read_dir(&parent)? {
        let entry = entry?;
        if pending_name(&entry.file_name().to_string_lossy())
            && entry.file_type()?.is_dir()
            && !live(&entry.path())?
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    Pending::new(&parent)
}

pub fn respond_to_open(
    root: &Path,
    reply: &str,
    handle: impl FnOnce() -> Result<()>,
) -> Result<bool> {
    ensure!(pending_name(reply), "Invalid open request");
    let path = root.join("opens").join(reply);
    ensure!(live(&path)?, "The Oryc open request expired");
    let result = handle().map_err(|e| e.to_string());
    let opened = result.is_ok();
    write(&path.join(REPLY), &result)?;
    Ok(opened)
}

pub fn send(root: &Path, id: String, action: Action) -> Result<Option<Inspection>> {
    let (seconds, timeout) = match action {
        Action::Open { .. } => (10, "Timed out waiting for Oryc to open the document"),
        Action::Annotate { .. } => (
            10,
            "Timed out waiting to annotate. Check that the document has finished loading in Oryc.",
        ),
        Action::Show { .. } => (
            10,
            "Timed out waiting to show the location. Check that the document has finished loading in Oryc.",
        ),
        Action::Wait { timeout_seconds } => (
            timeout_seconds,
            "Timed out waiting for Oryc to render the document",
        ),
        Action::ExportPdf {
            timeout_seconds, ..
        } => (
            timeout_seconds,
            "Timed out waiting for Oryc to export the PDF",
        ),
        Action::ClearAnnotation
        | Action::Focus
        | Action::Close
        | Action::Inspect
        | Action::RefreshComments => (10, "Timed out waiting for the Oryc window to respond"),
    };
    let pending = {
        let _lock = scan_lock(root)?;
        let (path, row) = windows(root)?
            .into_iter()
            .find(|(_, row)| row.document.id == id)
            .with_context(|| format!("No open document has Oryc ID '{id}'"))?;
        let pending = Pending::new(&path)?;
        write(
            &pending.path.path().join(REQUEST),
            &Request {
                id,
                document_id: row.document_id,
                action,
            },
        )?;
        pending
    };
    pending.wait(Duration::from_secs(seconds), timeout, || Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn competing_windows_cannot_claim_the_same_id() {
        let root = tempfile::tempdir().unwrap();
        let first = Window::register(root.path()).unwrap();
        let second = Window::register(root.path()).unwrap();
        let document = || OpenDocument {
            id: "preview".into(),
            target: Target::Local {
                path: "preview.png".into(),
            },
        };
        let (a, b) = thread::scope(|scope| {
            let a = scope.spawn(|| first.publish(document(), "first"));
            let b = scope.spawn(|| second.publish(document(), "second"));
            (a.join().unwrap(), b.join().unwrap())
        });
        assert_ne!(a.is_ok(), b.is_ok());
        assert_eq!(list(root.path()).unwrap().len(), 1);
        drop((first, second));
        assert!(list(root.path()).unwrap().is_empty());
    }

    #[test]
    fn reply_polling_starts_fast_and_backs_off_to_the_steady_interval() {
        let mut delay = REPLY_POLL_MIN;
        let mut schedule = vec![delay];
        for _ in 0..8 {
            delay = next_reply_poll(delay);
            schedule.push(delay);
        }
        let millis: Vec<_> = schedule.iter().map(Duration::as_millis).collect();
        assert_eq!(millis, [1, 2, 4, 8, 16, 32, 40, 40, 40]);
    }

    #[cfg(all(any(windows, target_os = "macos"), feature = "backend"))]
    #[test]
    fn request_watcher_wakes_the_window_for_each_request() {
        use std::sync::mpsc;
        let root = tempfile::tempdir().unwrap();
        let window = Window::register(root.path()).unwrap();
        window
            .publish(
                OpenDocument {
                    id: "notes".into(),
                    target: Target::Local {
                        path: "notes.md".into(),
                    },
                },
                "doc-1",
            )
            .unwrap();
        let (woken, wakes) = mpsc::channel();
        let _watcher = window
            .watch_requests(move || {
                let _ = woken.send(());
            })
            .unwrap();
        let window = &window;
        thread::scope(|scope| {
            // Serve only when the watcher fires, so a missing notification fails the test.
            let server = scope.spawn(move || {
                let mut handled = Vec::new();
                while handled.len() < 2 {
                    wakes
                        .recv_timeout(Duration::from_secs(5))
                        .expect("request watcher did not fire");
                    window
                        .handle_requests(|request| {
                            handled.push(request.document_id);
                            Ok(Delivery::Done)
                        })
                        .unwrap();
                }
                handled
            });
            for _ in 0..2 {
                assert!(
                    send(root.path(), "notes".into(), Action::Focus)
                        .unwrap()
                        .is_none()
                );
            }
            assert_eq!(server.join().unwrap(), ["doc-1", "doc-1"]);
        });
    }

    #[cfg(all(any(windows, target_os = "macos"), feature = "backend"))]
    #[test]
    fn only_a_published_request_wakes_the_window() {
        use notify::event::{
            AccessKind, CreateKind, EventKind, ModifyKind, RemoveKind, RenameMode,
        };
        let window = Path::new("control-v1").join("window");
        let request = window.join("request-QBfcgqbQNzDzel2WdCoMCUbO");
        let event = |kind, path: PathBuf| notify::Event::new(kind).add_path(path);
        let name_to = EventKind::Modify(ModifyKind::Name(RenameMode::To));
        let name_from = EventKind::Modify(ModifyKind::Name(RenameMode::From));
        let modified = EventKind::Modify(ModifyKind::Any);
        let created = EventKind::Create(CreateKind::Any);
        let removed = EventKind::Remove(RemoveKind::Any);
        // Event shapes recorded from one real request/reply exchange on Windows.
        for (kind, path) in [
            (name_to, request.join(REQUEST)),
            (modified, request.join(REQUEST)),
            (created, request.join(REQUEST)),
        ] {
            assert!(announces_request(&event(kind, path)), "{kind:?}");
        }
        for (kind, path) in [
            (created, request.clone()),
            (modified, request.clone()),
            (removed, request.clone()),
            (created, request.join(LEASE)),
            (removed, request.join(LEASE)),
            (created, request.join(".tmpT2vaoO")),
            (modified, request.join(".tmpT2vaoO")),
            (name_from, request.join(".tmpT2vaoO")),
            (removed, request.join(REQUEST)),
            (EventKind::Access(AccessKind::Any), request.join(REQUEST)),
            (name_to, request.join(REPLY)),
            (modified, request.join(REPLY)),
            (removed, request.join(REPLY)),
            (modified, window.join(DOCUMENT)),
        ] {
            assert!(
                !announces_request(&event(kind, path.clone())),
                "{kind:?} {path:?}"
            );
        }
    }

    #[test]
    fn same_window_can_replace_document_keeping_its_id() {
        let root = tempfile::tempdir().unwrap();
        let first = Window::register(root.path()).unwrap();
        let second = Window::register(root.path()).unwrap();
        first
            .publish(
                OpenDocument {
                    id: "notes".into(),
                    target: Target::Local {
                        path: "one.md".into(),
                    },
                },
                "doc-1",
            )
            .unwrap();
        first
            .publish(
                OpenDocument {
                    id: "notes".into(),
                    target: Target::Local {
                        path: "two.md".into(),
                    },
                },
                "doc-2",
            )
            .unwrap();
        assert!(
            second
                .publish(
                    OpenDocument {
                        id: "notes".into(),
                        target: Target::Local {
                            path: "three.md".into(),
                        },
                    },
                    "doc-3",
                )
                .is_err()
        );
        let rows = list(root.path()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "notes");
        assert_eq!(rows[0].target.path(), "two.md");
    }

    #[test]
    fn app_host_is_exclusive_and_delivers_requests() {
        let root = tempfile::tempdir().unwrap();
        assert!(!AppHost::is_running(root.path()).unwrap());
        assert!(!send_app(root.path(), AppAction::NewBlankWindow).unwrap());

        let host = AppHost::register(root.path()).unwrap().unwrap();
        assert!(AppHost::is_running(root.path()).unwrap());
        assert!(AppHost::register(root.path()).unwrap().is_none());

        let host_ref = &host;
        thread::scope(|scope| {
            let server = scope.spawn(move || {
                let mut seen = Vec::new();
                while seen.len() < 2 {
                    host_ref
                        .handle_requests(|action| {
                            seen.push(match action {
                                AppAction::NewBlankWindow => "blank".to_owned(),
                                AppAction::OpenWindow { id, .. } => id,
                            });
                            Ok(())
                        })
                        .unwrap();
                    thread::sleep(Duration::from_millis(5));
                }
                seen
            });
            assert!(send_app(root.path(), AppAction::NewBlankWindow).unwrap());
            assert!(
                send_app(
                    root.path(),
                    AppAction::OpenWindow {
                        id: "fig".into(),
                        target: Target::Local {
                            path: "/tmp/fig.png".into(),
                        },
                        root: None,
                        hidden: false,
                        e2e_child: false,
                    },
                )
                .unwrap()
            );
            assert_eq!(server.join().unwrap(), ["blank", "fig"]);
        });

        drop(host);
        assert!(!AppHost::is_running(root.path()).unwrap());
    }
}
