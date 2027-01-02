use crate::{
    auth::{Broker, Changed},
    failure::{NotRegularFile, PendingFile, is_missing, is_pending},
    ssh::Session,
    *,
};
use anyhow::{Context, Result, ensure};
use notify::Watcher;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::AsyncReadExt,
    sync::{Mutex as AsyncMutex, Notify, Semaphore},
};
use tokio_util::sync::CancellationToken;

const MAX_REMOTE_VERIFY_BYTES: u64 = 1024 * 1024;
/// How long a local file must be untouched to be opened without waiting for a write to finish.
const SETTLED_AGE: Duration = Duration::from_secs(5);

fn file_stamp(path: &Path) -> Option<(u64, SystemTime)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// Whether a file last modified at `modified` (nanoseconds since 1970) is not being written at `now`.
/// A time in the future says nothing about that, so it does not count.
fn is_settled(modified: u64, now: SystemTime) -> bool {
    now.duration_since(UNIX_EPOCH + Duration::from_nanos(modified))
        .is_ok_and(|age| age >= SETTLED_AGE)
}

struct Snapshot {
    path: PathBuf,
    hash: [u8; 32],
    leases: u32,
    valid: Option<bool>,
}
struct Document {
    info: Mutex<DocumentInfo>,
    snapshots: Mutex<HashMap<String, Snapshot>>,
    cache: tempfile::TempDir,
    cancel: CancellationToken,
    wake: Arc<Notify>,
    retry: Notify,
    session: AsyncMutex<Option<Arc<Session>>>,
    markdown_roots: AsyncMutex<Option<(Option<String>, String, String)>>,
    recent_id: Option<String>,
}
struct BrowseSession {
    target: Target,
    session: AsyncMutex<Option<Session>>,
    cancel: CancellationToken,
}
pub struct App {
    transition: Mutex<()>,
    /// Held from reading or changing a document's view until the recent files have it.
    /// Take it before any other lock except `transition`.
    view_saves: Mutex<()>,
    control: OnceLock<Arc<control::Window>>,
    documents: Mutex<Vec<Arc<Document>>>,
    store: Mutex<Store>,
    store_stamp: Mutex<Option<(u64, SystemTime)>>,
    browsers: Mutex<HashMap<String, Arc<BrowseSession>>>,
    attempts: Mutex<HashMap<String, CancellationToken>>,
    warning: Mutex<Option<String>>,
    writable: bool,
    config_file: PathBuf,
    comments_dir: PathBuf,
    cache_dir: PathBuf,
    _cache: crate::cache::Cache,
    trust_file: PathBuf,
    pub broker: Arc<Broker>,
    changed: Changed,
    recents_changed: Option<Changed>,
    document_changed: Option<Changed>,
    transfers: Semaphore,
    settings_watcher: OnceLock<notify::RecommendedWatcher>,
}
impl App {
    pub fn new(
        config_dir: PathBuf,
        cache_dir: PathBuf,
        changed: Changed,
        recents_changed: Option<Changed>,
        document_changed: Option<Changed>,
    ) -> Result<Arc<Self>> {
        std::fs::create_dir_all(&config_dir)?;
        std::fs::create_dir_all(&cache_dir)?;
        let config_file = config_dir.join("settings.json");
        let (store, warning, writable) = match persistence::load(&config_file) {
            Ok(store) => (store, None, true),
            Err(e) => (
                Store::default(),
                Some(format!(
                    "Settings could not be loaded; using defaults without overwriting the file: {e}"
                )),
                false,
            ),
        };
        let cache = crate::cache::Cache::new(&cache_dir)?;
        let cache_dir = cache.path.clone();
        let store_stamp = file_stamp(&config_file);
        let app = Arc::new(Self {
            transition: Mutex::new(()),
            view_saves: Mutex::new(()),
            control: OnceLock::new(),
            documents: Mutex::new(vec![]),
            store: Mutex::new(store),
            store_stamp: Mutex::new(store_stamp),
            browsers: Mutex::new(HashMap::new()),
            attempts: Mutex::new(HashMap::new()),
            warning: Mutex::new(warning),
            writable,
            config_file,
            comments_dir: crate::comments::directory(&config_dir),
            cache_dir,
            _cache: cache,
            trust_file: config_dir.join("known_hosts"),
            broker: Arc::new(Broker::new(changed.clone())),
            changed,
            recents_changed,
            document_changed,
            transfers: Semaphore::new(4),
            settings_watcher: OnceLock::new(),
        });
        if let Some(watcher) = app.watch_page_colors() {
            let _ = app.settings_watcher.set(watcher);
        }
        Ok(app)
    }
    fn refresh_store(&self) -> MutexGuard<'_, Store> {
        let mut current = self.store.lock().unwrap();
        if self.writable {
            let stamp = file_stamp(&self.config_file);
            let mut cached = self.store_stamp.lock().unwrap();
            if stamp != *cached
                && let Ok(store) = persistence::load(&self.config_file)
            {
                *current = store;
                *cached = stamp;
            }
        }
        current
    }
    pub fn current_document(&self) -> Option<DocumentInfo> {
        self.documents
            .lock()
            .unwrap()
            .first()
            .map(|d| d.info.lock().unwrap().clone())
    }
    /// Reports page colors chosen in another window, which is another process,
    /// so that open pages change without waiting to be focused.
    fn watch_page_colors(self: &Arc<Self>) -> Option<notify::RecommendedWatcher> {
        let app = Arc::downgrade(self);
        let shown = Mutex::new(self.store.lock().unwrap().settings.page_colors.clone());
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                let ours = event.is_ok_and(|event| {
                    event
                        .paths
                        .iter()
                        .any(|path| path.file_name() == Some("settings.json".as_ref()))
                });
                let Some(app) = app.upgrade().filter(|_| ours) else {
                    return;
                };
                let page_colors = app.refresh_store().settings.page_colors.clone();
                let mut shown = shown.lock().unwrap();
                if *shown != page_colors {
                    *shown = page_colors;
                    (app.changed)();
                }
            })
            .ok()?;
        watcher
            .watch(
                self.config_file.parent()?,
                notify::RecursiveMode::NonRecursive,
            )
            .ok()?;
        Some(watcher)
    }
    pub fn state(&self) -> State {
        let document = self.current_document();
        let store = self.refresh_store();
        State {
            document,
            challenges: self.broker.list(),
            recents: store.recents.clone(),
            settings: store.settings.clone(),
            warning: self.warning.lock().unwrap().clone(),
            recolor_pages: false,
        }
    }
    fn mutate_store_if(&self, mutate: impl FnOnce(&mut Store) -> bool) -> bool {
        if !self.writable {
            return false;
        }
        match persistence::update_if(&self.config_file, mutate) {
            Ok(store) => {
                *self.store.lock().unwrap() = store;
                *self.store_stamp.lock().unwrap() = file_stamp(&self.config_file);
                true
            }
            Err(error) => {
                *self.warning.lock().unwrap() =
                    Some(format!("Could not save preferences: {error}"));
                false
            }
        }
    }
    fn mutate_store(&self, mutate: impl FnOnce(&mut Store)) -> bool {
        self.mutate_store_if(|store| {
            mutate(store);
            true
        })
    }
    fn mutate_recent_list(&self, mutate: impl FnOnce(&mut Vec<Recent>)) {
        let Some(notify) = &self.recents_changed else {
            self.mutate_store(|store| mutate(&mut store.recents));
            return;
        };
        let mut changed = false;
        let saved = self.mutate_store(|store| {
            let previous: Vec<_> = store
                .recents
                .iter()
                .map(|recent| recent.id.clone())
                .collect();
            mutate(&mut store.recents);
            changed = previous
                .iter()
                .ne(store.recents.iter().map(|recent| &recent.id));
        });
        if saved && changed {
            notify();
        }
    }
    pub fn launch_error(&self, message: String) {
        *self.warning.lock().unwrap() = Some(message);
        (self.changed)();
    }
    pub fn recents(&self) -> Vec<Recent> {
        self.refresh_store().recents.clone()
    }
    fn document(&self, id: &str) -> Result<Arc<Document>> {
        self.documents
            .lock()
            .unwrap()
            .iter()
            .find(|d| d.info.lock().unwrap().id == id)
            .cloned()
            .context("This document has been closed")
    }
    pub fn open(self: &Arc<Self>, target: Target) -> Result<String> {
        self.open_at(target, None)
    }
    pub fn open_at(self: &Arc<Self>, mut target: Target, root: Option<String>) -> Result<String> {
        self.open_with_session(&mut target, None, root, None, None)
    }
    pub fn open_recent(self: &Arc<Self>, recent_id: &str) -> Result<String> {
        self.open_recent_with_session(recent_id, None)
    }
    fn open_recent_with_session(
        self: &Arc<Self>,
        recent_id: &str,
        session: Option<Session>,
    ) -> Result<String> {
        let Some(recent) = self
            .recents()
            .into_iter()
            .find(|recent| recent.id == recent_id)
        else {
            if let Some(notify) = &self.recents_changed {
                notify();
            }
            anyhow::bail!("This file is no longer in Recent files.");
        };
        if let Target::Local { path } = &recent.target {
            let missing = match std::fs::metadata(path) {
                Ok(meta) => !meta.is_file(),
                Err(error) => error.kind() == std::io::ErrorKind::NotFound,
            };
            if missing {
                self.remove_recent(Some(&recent.id));
                anyhow::bail!(
                    "{} is no longer available and was removed from Recent files.",
                    recent.name
                );
            }
        }
        let mut target = recent.target;
        self.open_with_session(
            &mut target,
            session.map(Arc::new),
            recent.asset_root,
            None,
            Some(recent.id),
        )
    }
    pub fn enable_control(&self, window: Arc<control::Window>) {
        let _ = self.control.set(window);
    }
    pub fn open_named(
        self: &Arc<Self>,
        mut target: Target,
        root: Option<String>,
        id: String,
    ) -> Result<String> {
        control::validate_id(&id)?;
        ensure!(
            self.control.get().is_some(),
            "Oryc command exchange is unavailable"
        );
        self.open_with_session(&mut target, None, root, Some(id), None)
    }
    fn publish(&self, id: &str, document_id: &str, target: &Target) -> Result<()> {
        if let Some(window) = self.control.get() {
            window.publish(
                control::OpenDocument {
                    id: id.into(),
                    target: target.clone(),
                },
                document_id,
            )?;
        }
        Ok(())
    }
    fn open_with_session(
        self: &Arc<Self>,
        target: &mut Target,
        session: Option<Arc<Session>>,
        root: Option<String>,
        name_id: Option<String>,
        recent_id: Option<String>,
    ) -> Result<String> {
        launch::canonicalize_target(target);
        if let Target::Remote { host, path, .. } = target {
            launch::validate_host(host)?;
            ensure!(
                path.starts_with('/') && !path.contains('\0'),
                "Use an absolute remote file path"
            );
        }
        let format = DocumentFormat::from_name(target.path());
        if let Some(root) = &root {
            ensure!(
                format == DocumentFormat::Markdown,
                "An asset root is only used for Markdown"
            );
            ensure!(
                !root.contains('\0')
                    && match target {
                        Target::Local { .. } => Path::new(root).is_absolute(),
                        Target::Remote { .. } => root.starts_with('/'),
                    },
                "Use an absolute asset root on the document's host"
            );
        }
        let _transition = self.transition.lock().unwrap();
        let existing = self
            .documents
            .lock()
            .unwrap()
            .iter()
            .find(|d| d.info.lock().unwrap().target == *target)
            .cloned();
        if let Some(existing) = existing {
            let mut info = existing.info.lock().unwrap();
            let id = info.id.clone();
            if let Some(name_id) = name_id {
                self.publish(&name_id, &id, target)?;
                info.oryc_id = name_id;
            }
            if let Some(root) = root {
                info.asset_root = Some(root.clone());
                drop(info);
                self.mutate_store(|store| {
                    if let Some(recent) = store
                        .recents
                        .iter_mut()
                        .find(|recent| recent.target == *target)
                    {
                        recent.asset_root = Some(root);
                    }
                });
            } else {
                drop(info);
            }
            (self.changed)();
            return Ok(id);
        }
        let id = uuid::Uuid::new_v4().to_string();
        // A file reopened right after it was closed may still be having its view saved.
        drop(self.view_saves.lock().unwrap());
        let recent = self
            .store
            .lock()
            .unwrap()
            .recents
            .iter()
            .find(|r| r.target == *target)
            .cloned();
        let view = recent
            .as_ref()
            .map(|r| r.view.clone())
            .unwrap_or_default()
            .sanitize();
        let name = target
            .path()
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("File")
            .to_owned();
        let oryc_id = name_id.unwrap_or_else(|| launch::target_id(target));
        let cache = tempfile::tempdir_in(&self.cache_dir)?;
        self.publish(&oryc_id, &id, target)?;
        let initial_comments =
            crate::comments::load(&self.comments_dir, target).unwrap_or_default();
        let document = Arc::new(Document {
            info: Mutex::new(DocumentInfo {
                id: id.clone(),
                oryc_id,
                target: target.clone(),
                format,
                name,
                status: DocumentStatus::Opening,
                detail: String::new(),
                generation: 1,
                revision: 0,
                snapshot: None,
                confirmed: None,
                rendered_revision: None,
                rendered: None,
                annotation: None,
                navigation: None,
                comments: initial_comments,
                view,
                asset_root: root.or_else(|| recent.and_then(|recent| recent.asset_root)),
            }),
            snapshots: Mutex::new(HashMap::new()),
            cache,
            cancel: CancellationToken::new(),
            wake: Arc::new(Notify::new()),
            retry: Notify::new(),
            session: AsyncMutex::new(session),
            markdown_roots: AsyncMutex::new(None),
            recent_id,
        });
        if self.writable {
            *self.warning.lock().unwrap() = None;
        }
        {
            let mut documents = self.documents.lock().unwrap();
            for old in documents.drain(..) {
                old.cancel.cancel();
                self.broker.cancel(&old.info.lock().unwrap().id);
            }
            documents.push(document.clone());
        }
        if let Some(notify) = &self.document_changed {
            notify();
        }
        let app = self.clone();
        tokio::spawn(async move {
            app.watch(document).await;
        });
        (self.changed)();
        Ok(id)
    }
    pub fn close(&self, id: &str) -> Result<()> {
        let _transition = self.transition.lock().unwrap();
        let mut documents = self.documents.lock().unwrap();
        let index = documents
            .iter()
            .position(|d| d.info.lock().unwrap().id == id)
            .context("Document already closed")?;
        if let Some(window) = self.control.get() {
            window.clear()?;
        }
        let doc = documents.remove(index);
        doc.cancel.cancel();
        self.broker.cancel(id);
        drop(documents);
        if let Some(notify) = &self.document_changed {
            notify();
        }
        (self.changed)();
        Ok(())
    }
    /// Return false while the first revision is still being rendered.
    pub fn annotate(
        &self,
        id: &str,
        document_id: &str,
        annotation: control::Annotation,
    ) -> Result<bool> {
        annotation.validate()?;
        let control::Annotation { anchor, message } = annotation;
        self.apply_anchor(id, document_id, anchor, |info, token, anchor| {
            info.annotation = Some(control::Highlight {
                token,
                annotation: control::Annotation { anchor, message },
            });
        })
    }
    pub fn show(&self, id: &str, document_id: &str, anchor: control::Anchor) -> Result<bool> {
        anchor.validate()?;
        self.apply_anchor(id, document_id, anchor, |info, token, anchor| {
            info.navigation = Some(control::Navigation { token, anchor });
        })
    }
    fn apply_anchor(
        &self,
        id: &str,
        document_id: &str,
        anchor: control::Anchor,
        apply: impl FnOnce(&mut DocumentInfo, String, control::Anchor),
    ) -> Result<bool> {
        let _transition = self.transition.lock().unwrap();
        let doc = self.document(document_id)?;
        let mut info = doc.info.lock().unwrap();
        ensure!(info.oryc_id == id, "The Oryc ID has changed");
        let Some(rendered) = &info.rendered else {
            return Ok(false);
        };
        anchor.validate_rendered(rendered)?;
        apply(&mut info, uuid::Uuid::new_v4().to_string(), anchor);
        drop(info);
        (self.changed)();
        Ok(true)
    }
    pub fn clear_annotation(&self, id: &str, document_id: &str) -> Result<()> {
        self.with_open_document(id, document_id, || {
            let doc = self.document(document_id)?;
            doc.info.lock().unwrap().annotation = None;
            (self.changed)();
            Ok(())
        })?
    }
    fn update_comments<T>(
        &self,
        document_id: &str,
        mutate: impl FnOnce(&Target) -> Result<(T, Vec<crate::comments::Comment>)>,
    ) -> Result<T> {
        let doc = self.document(document_id)?;
        let target = doc.info.lock().unwrap().target.clone();
        let (value, updated) = mutate(&target)?;
        doc.info.lock().unwrap().comments = updated;
        (self.changed)();
        Ok(value)
    }
    pub fn add_comment(
        &self,
        document_id: &str,
        anchor: crate::comments::CommentAnchor,
        body: String,
    ) -> Result<crate::comments::Comment> {
        self.update_comments(document_id, |target| {
            crate::comments::add(
                &self.comments_dir,
                target,
                crate::comments::CommentAuthor::User,
                anchor,
                body,
            )
        })
    }
    pub fn reply_comment(
        &self,
        document_id: &str,
        comment_id: &str,
        body: String,
    ) -> Result<crate::comments::Comment> {
        self.update_comments(document_id, |target| {
            crate::comments::reply(
                &self.comments_dir,
                target,
                comment_id,
                crate::comments::CommentAuthor::User,
                body,
            )
        })
    }
    pub fn move_comment(
        &self,
        document_id: &str,
        comment_id: &str,
        anchor: crate::comments::CommentAnchor,
    ) -> Result<crate::comments::Comment> {
        self.update_comments(document_id, |target| {
            crate::comments::relocate(
                &self.comments_dir,
                target,
                comment_id,
                crate::comments::CommentAuthor::User,
                anchor,
            )
        })
    }
    pub fn set_comment_status(
        &self,
        document_id: &str,
        comment_id: &str,
        status: crate::comments::CommentStatus,
    ) -> Result<crate::comments::Comment> {
        self.update_comments(document_id, |target| {
            crate::comments::set_status(&self.comments_dir, target, comment_id, status)
        })
    }
    pub fn delete_comment(&self, document_id: &str, comment_id: &str) -> Result<()> {
        self.update_comments(document_id, |target| {
            crate::comments::delete(&self.comments_dir, target, comment_id)
        })
    }
    pub fn focus_comment(&self, document_id: &str, comment_id: &str) -> Result<()> {
        let doc = self.document(document_id)?;
        let mut info = doc.info.lock().unwrap();
        let comment = info
            .comments
            .iter()
            .find(|comment| comment.id == comment_id)
            .context("Comment not found")?
            .clone();
        if let Some(anchor) = comment.anchor.to_navigation_anchor()
            && let Some(rendered) = &info.rendered
            && anchor.validate_rendered(rendered).is_ok()
        {
            info.navigation = Some(control::Navigation {
                token: uuid::Uuid::new_v4().to_string(),
                anchor,
            });
            drop(info);
            (self.changed)();
        }
        Ok(())
    }
    pub fn refresh_comments(&self, id: &str, document_id: &str) -> Result<()> {
        self.with_open_document(id, document_id, || {
            let doc = self.document(document_id)?;
            let target = doc.info.lock().unwrap().target.clone();
            let comments = crate::comments::load(&self.comments_dir, &target)?;
            doc.info.lock().unwrap().comments = comments;
            (self.changed)();
            Ok(())
        })?
    }
    pub fn inspect(&self, id: &str, document_id: &str) -> Result<control::Inspection> {
        self.with_open_document(id, document_id, || {
            let doc = self.document(document_id)?;
            let info = doc.info.lock().unwrap();
            Ok(control::Inspection {
                id: info.oryc_id.clone(),
                target: info.target.clone(),
                format: info.format,
                status: info.status,
                detail: info.detail.clone(),
                ready: info.rendered_revision.is_some(),
                rendered_revision: info.rendered_revision,
                rendered: info.rendered.clone(),
                open_comments: info
                    .comments
                    .iter()
                    .filter(|comment| comment.status == crate::comments::CommentStatus::Open)
                    .count(),
            })
        })?
    }
    pub fn with_open_document<T>(
        &self,
        id: &str,
        document_id: &str,
        action: impl FnOnce() -> T,
    ) -> Result<T> {
        let _transition = self.transition.lock().unwrap();
        let doc = self.document(document_id)?;
        ensure!(
            doc.info.lock().unwrap().oryc_id == id,
            "The Oryc ID has changed"
        );
        Ok(action())
    }
    pub fn dismiss_annotation(&self, id: &str, token: &str) -> Result<()> {
        let doc = self.document(id)?;
        let mut info = doc.info.lock().unwrap();
        if info
            .annotation
            .as_ref()
            .is_some_and(|annotation| annotation.token == token)
        {
            info.annotation = None;
            drop(info);
            (self.changed)();
        }
        Ok(())
    }
    pub fn retry(&self, id: &str) -> Result<()> {
        let doc = self.document(id)?;
        doc.retry.notify_one();
        doc.wake.notify_one();
        Ok(())
    }
    pub fn update_view(&self, id: &str, view: View) -> Result<()> {
        let doc = self.document(id)?;
        let sanitized = view.sanitize();
        let _saving = self.view_saves.lock().unwrap();
        let (target, changed) = {
            let mut info = doc.info.lock().unwrap();
            let changed = info.view != sanitized;
            if changed {
                info.view = sanitized.clone();
            }
            (info.target.clone(), changed)
        };
        if !changed {
            return Ok(());
        }
        self.mutate_store_if(|store| {
            if let Some(recent) = store.recents.iter_mut().find(|r| r.target == target)
                && recent.view != sanitized
            {
                recent.view = sanitized;
                return true;
            }
            false
        });
        Ok(())
    }
    pub fn remove_recent(&self, id: Option<&str>) {
        self.mutate_recent_list(|recents| recents.retain(|r| id.is_some_and(|id| r.id != id)));
        (self.changed)();
    }
    pub fn settings(&self, settings: Settings) -> Result<()> {
        ensure!(
            (500..=10000).contains(&settings.poll_ms)
                && (5000..=300000).contains(&settings.verify_ms)
                && (1..=2048).contains(&settings.max_mb),
            "Invalid update interval or size limit"
        );
        ensure!(
            ["dark", "light", "system"].contains(&settings.theme.as_str()),
            "Invalid theme"
        );
        // Page colors are set on their own, so a Preferences dialog opened
        // before they changed cannot put the old choice back.
        self.mutate_store(|store| {
            let page_colors = std::mem::take(&mut store.settings.page_colors);
            store.settings = Settings {
                page_colors,
                ..settings
            };
        });
        (self.changed)();
        Ok(())
    }
    pub fn set_page_colors(&self, page_colors: String) -> Result<()> {
        ensure!(
            ["original", "night", "contrast"].contains(&page_colors.as_str()),
            "Invalid page colors"
        );
        self.mutate_store(|store| store.settings.page_colors = page_colors);
        (self.changed)();
        Ok(())
    }
    pub fn snapshot_path(&self, id: &str, snapshot: &str) -> Result<PathBuf> {
        let doc = self.document(id)?;
        let mut snapshots = doc.snapshots.lock().unwrap();
        let entry = snapshots
            .get_mut(snapshot)
            .context("Snapshot expired; retry the current revision")?;
        entry.leases += 1;
        Ok(entry.path.clone())
    }
    pub async fn snapshot(&self, id: &str, snapshot: &str) -> Result<Vec<u8>> {
        let path = self.snapshot_path(id, snapshot)?;
        match tokio::fs::read(&path).await {
            Ok(bytes) => Ok(bytes),
            Err(err) => {
                let _ = self.release(id, snapshot);
                Err(err.into())
            }
        }
    }
    pub fn release(&self, id: &str, snapshot: &str) -> Result<()> {
        let doc = self.document(id)?;
        if let Some(s) = doc.snapshots.lock().unwrap().get_mut(snapshot) {
            s.leases = s.leases.saturating_sub(1);
        }
        Ok(())
    }
    async fn markdown_target(doc: &Document, relative: &str) -> Result<(Target, String)> {
        ensure!(
            !relative.is_empty()
                && relative.len() <= 4096
                && !relative.starts_with('/')
                && !relative.contains(['\\', ':', '\0', '\r', '\n']),
            "Use a relative path on the same source"
        );
        let (mut target, root) = {
            let info = doc.info.lock().unwrap();
            ensure!(
                info.format == DocumentFormat::Markdown,
                "Open a Markdown file first"
            );
            (info.target.clone(), info.asset_root.clone())
        };
        let root = match &mut target {
            Target::Local { path } => {
                let parent = Path::new(path)
                    .parent()
                    .context("Markdown has no parent folder")?;
                let base = tokio::fs::canonicalize(parent).await?;
                let root = match root {
                    Some(root) => tokio::fs::canonicalize(root).await?,
                    None => base.clone(),
                };
                let resolved = tokio::fs::canonicalize(base.join(relative)).await?;
                ensure!(
                    base.starts_with(&root) && resolved.starts_with(&root),
                    "Path is outside the Markdown root"
                );
                *path = resolved.to_string_lossy().into_owned();
                root.to_string_lossy().into_owned()
            }
            Target::Remote { path, .. } => {
                let session = doc
                    .session
                    .lock()
                    .await
                    .clone()
                    .context("The SSH connection is unavailable")?;
                let (base, root) = {
                    let mut cached = doc.markdown_roots.lock().await;
                    if let Some((cached_key, base, canonical_root)) = cached.as_ref()
                        && *cached_key == root
                    {
                        (base.clone(), canonical_root.clone())
                    } else {
                        let parent = path
                            .rsplit_once('/')
                            .context("Markdown has no parent folder")?
                            .0;
                        let base = session
                            .sftp
                            .canonicalize(if parent.is_empty() { "/" } else { parent })
                            .await?;
                        let canonical_root = match root.as_deref() {
                            Some(root) => session.sftp.canonicalize(root).await?,
                            None => base.clone(),
                        };
                        *cached = Some((root, base.clone(), canonical_root.clone()));
                        (base, canonical_root)
                    }
                };
                let resolved = session
                    .sftp
                    .canonicalize(format!("{}/{relative}", base.trim_end_matches('/')))
                    .await?;
                let within = |path: &str| {
                    path.starts_with('/')
                        && (path == root
                            || path
                                .strip_prefix(root.trim_end_matches('/'))
                                .is_some_and(|suffix| suffix.starts_with('/')))
                };
                ensure!(
                    root.starts_with('/') && within(&base) && within(&resolved),
                    "Path is outside the Markdown root"
                );
                *path = resolved;
                root
            }
        };
        Ok((target, root))
    }

    pub async fn markdown_image(&self, id: &str, relative: &str) -> Result<Vec<u8>> {
        let doc = self.document(id)?;
        // Inline assets share transfer capacity with the document watcher.
        let operation = async {
            let _permit = self.transfers.acquire().await?;
            let (target, _) = Self::markdown_target(&doc, relative).await?;
            ensure!(
                DocumentFormat::from_name(relative).is_image()
                    && DocumentFormat::from_name(target.path()).is_image(),
                "Only PNG, JPEG, WebP, and SVG images can be embedded"
            );
            let max = self.store.lock().unwrap().settings.max_mb.min(16) * 1024 * 1024;
            match target {
                Target::Local { path } => Self::read_local_file(Path::new(&path), max).await,
                Target::Remote { path, .. } => {
                    let session = doc
                        .session
                        .lock()
                        .await
                        .clone()
                        .context("The SSH connection is unavailable")?;
                    session.fetch(&path, max).await
                }
            }
        };
        tokio::select! {
            _ = doc.cancel.cancelled() => anyhow::bail!("The document was closed"),
            result = operation => result,
        }
    }

    pub async fn open_markdown_link(self: &Arc<Self>, id: &str, relative: &str) -> Result<String> {
        let doc = self.document(id)?;
        let (mut target, root) = Self::markdown_target(&doc, relative).await?;
        ensure!(
            DocumentFormat::supports_name(target.path()),
            "This link does not point to a supported file"
        );
        let current = doc.info.lock().unwrap().target.clone();
        if target == current {
            return Ok(id.into());
        }
        let root =
            (DocumentFormat::from_name(target.path()) == DocumentFormat::Markdown).then_some(root);
        let session = {
            let mut session = doc.session.lock().await;
            ensure!(!doc.cancel.is_cancelled(), "The document was closed");
            session.take()
        };
        self.open_with_session(&mut target, session, root, None, None)
    }
    pub fn acknowledge(
        &self,
        id: &str,
        generation: u64,
        snapshot: &str,
        success: bool,
        rendered: Option<control::Rendered>,
    ) -> Result<()> {
        let doc = self.document(id)?;
        let saving = self.view_saves.lock().unwrap();
        let mut info = doc.info.lock().unwrap();
        ensure!(info.generation == generation, "Stale document generation");
        ensure!(
            doc.snapshots.lock().unwrap().contains_key(snapshot),
            "Snapshot has expired"
        );
        if let Some(s) = doc.snapshots.lock().unwrap().get_mut(snapshot) {
            s.leases = s.leases.saturating_sub(1);
            s.valid = Some(success);
        }
        let first_render = info.confirmed.is_none();
        if success {
            if info.confirmed.as_deref() != Some(snapshot) {
                info.rendered_revision = Some(info.rendered_revision.unwrap_or_default() + 1);
                info.rendered = rendered;
                info.annotation = None;
                info.navigation = None;
            }
            info.confirmed = Some(snapshot.into());
            if info.snapshot.as_deref() == Some(snapshot) {
                info.status = DocumentStatus::Watching;
                info.detail.clear();
            }
        } else if info.snapshot.as_deref() == Some(snapshot) {
            info.status = DocumentStatus::Invalid;
            info.detail = if info.confirmed.is_some() {
                "The updated file could not be rendered. Keeping the previous preview; waiting for a good rebuild."
            } else {
                "The file could not be rendered. Waiting for a complete, valid revision."
            }.into();
            info.snapshot = info.confirmed.clone();
        }
        // Retain a few recent immutable revisions for a frontend staging concurrently with a fetch.
        Self::retire(&doc, &info);
        let recorded = info.clone();
        drop(info);
        if success {
            self.mutate_recent_list(|recents| {
                let existing = recents
                    .iter()
                    .find(|r| r.target == recorded.target)
                    .cloned();
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                let recent = Recent {
                    id: existing
                        .as_ref()
                        .map(|r| r.id.clone())
                        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                    target: recorded.target.clone(),
                    name: recorded.name.clone(),
                    opened: if first_render {
                        now
                    } else {
                        existing.as_ref().map(|r| r.opened).unwrap_or(now)
                    },
                    view: recorded.view.clone(),
                    asset_root: recorded.asset_root.clone(),
                };
                recents.retain(|r| r.target != recorded.target);
                recents.push(recent);
                recents.sort_by_key(|r| std::cmp::Reverse(r.opened));
                recents.truncate(30);
            });
        }
        drop(saving);
        (self.changed)();
        Ok(())
    }
    fn retire(doc: &Document, info: &DocumentInfo) {
        let mut snapshots = doc.snapshots.lock().unwrap();
        if snapshots.len() <= 4 {
            return;
        }
        let remove: Vec<_> = snapshots
            .iter()
            .filter(|(id, s)| {
                s.leases == 0
                    && Some(id.as_str()) != info.snapshot.as_deref()
                    && Some(id.as_str()) != info.confirmed.as_deref()
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in remove {
            if let Some(old) = snapshots.remove(&id) {
                let _ = std::fs::remove_file(old.path);
            }
        }
    }
    fn status(&self, doc: &Document, status: DocumentStatus, detail: String) {
        if doc.cancel.is_cancelled() {
            return;
        }
        let mut info = doc.info.lock().unwrap();
        if info.status == status && info.detail == detail {
            return;
        }
        info.status = status;
        info.detail = detail;
        drop(info);
        (self.changed)();
    }
    async fn session(&self, doc: &Document, target: &Target) -> Result<Arc<Session>> {
        let mut session = doc.session.lock().await;
        if let Some(existing) = session.as_ref() {
            return Ok(existing.clone());
        }
        self.status(
            doc,
            DocumentStatus::Connecting,
            "Connecting securely over SSH".into(),
        );
        let id = doc.info.lock().unwrap().id.clone();
        let connected = Arc::new(
            Session::connect(
                target,
                &id,
                self.broker.clone(),
                self.trust_file.clone(),
                &doc.cancel,
            )
            .await?,
        );
        *session = Some(connected.clone());
        Ok(connected)
    }
    async fn metadata(&self, doc: &Document, target: &Target) -> Result<(u64, u64)> {
        match target {
            Target::Local { path } => {
                let meta = tokio::fs::metadata(path)
                    .await
                    .context("Local file is unavailable")?;
                ensure!(meta.is_file(), NotRegularFile("Select a regular file"));
                Ok((
                    meta.len(),
                    meta.modified()?
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos() as u64,
                ))
            }
            Target::Remote { path, .. } => {
                let session = self.session(doc, target).await?;
                let meta = session.metadata(path).await?;
                ensure!(
                    meta.is_regular(),
                    NotRegularFile("Select a regular remote file")
                );
                Ok((meta.size.unwrap_or(0), meta.mtime.unwrap_or(0) as u64))
            }
        }
    }
    async fn read_local_file(path: &Path, max: u64) -> Result<Vec<u8>> {
        let before = tokio::fs::metadata(path).await?;
        ensure!(before.is_file(), NotRegularFile("Select a regular file"));
        ensure!(before.len() <= max, "File exceeds configured size limit");
        let mut bytes = Vec::with_capacity(usize::try_from(before.len()).unwrap_or(0));
        tokio::fs::File::open(path)
            .await?
            .take(max + 1)
            .read_to_end(&mut bytes)
            .await?;
        let after = tokio::fs::metadata(path).await?;
        ensure!(
            bytes.len() as u64 == before.len()
                && before.len() == after.len()
                && before.modified()? == after.modified()?,
            PendingFile("File changed during read; waiting for a complete rebuild")
        );
        Ok(bytes)
    }

    async fn fetch(
        &self,
        doc: &Document,
        target: &Target,
        max: u64,
        announce: bool,
    ) -> Result<Vec<u8>> {
        let _permit = self.transfers.acquire().await?;
        if announce {
            self.status(
                doc,
                if matches!(target, Target::Remote { .. }) {
                    DocumentStatus::Downloading
                } else {
                    DocumentStatus::Reading
                },
                "Reading a complete snapshot".into(),
            );
        }
        let bytes = match target {
            Target::Local { path } => Self::read_local_file(Path::new(path), max).await?,
            Target::Remote { path, .. } => {
                let session = self.session(doc, target).await?;
                session.fetch(path, max).await?
            }
        };
        ensure!(
            bytes.len() as u64 <= max,
            "File exceeds configured size limit"
        );
        ensure!(
            !bytes.is_empty() || doc.info.lock().unwrap().format == DocumentFormat::Markdown,
            PendingFile("File is empty; waiting for a complete rebuild")
        );
        Ok(bytes)
    }
    async fn watch(self: Arc<Self>, doc: Arc<Document>) {
        let target = doc.info.lock().unwrap().target.clone();
        let mut watcher = None;
        if let Target::Local { path } = &target {
            let wake = doc.wake.clone();
            let watched = PathBuf::from(path);
            if let Ok(mut w) =
                notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                    if event.is_ok_and(|e| {
                        matches!(
                            e.kind,
                            notify::EventKind::Create(_)
                                | notify::EventKind::Modify(_)
                                | notify::EventKind::Remove(_)
                        ) && e.paths.iter().any(|p| p.file_name() == watched.file_name())
                    }) {
                        wake.notify_one();
                    }
                })
            {
                if let Some(parent) = Path::new(path).parent() {
                    let _ = w.watch(parent, notify::RecursiveMode::NonRecursive);
                }
                watcher = Some(w);
            }
        }
        let mut previous = None;
        let mut checked = Instant::now();
        let mut force_verify = true;
        let mut failures = 0u32;
        loop {
            if doc.cancel.is_cancelled() {
                break;
            }
            let settings = self.store.lock().unwrap().settings.clone();
            let operation = async {
                let metadata = self.metadata(&doc, &target).await?;
                let metadata_changed = previous != Some(metadata);
                let explicit_or_changed = metadata_changed || force_verify;
                let periodic_due = !explicit_or_changed
                    && checked.elapsed() >= Duration::from_millis(settings.verify_ms);
                let should_periodic_verify = periodic_due
                    && match &target {
                        Target::Local { .. } => true,
                        Target::Remote { .. } => {
                            metadata.1 == 0 || metadata.0 <= MAX_REMOTE_VERIFY_BYTES
                        }
                    };
                if explicit_or_changed || should_periodic_verify {
                    // Only the first load can skip the wait: later ones follow a change or a failure.
                    let settled = previous.is_none()
                        && failures == 0
                        && matches!(target, Target::Local { .. })
                        && is_settled(metadata.1, SystemTime::now());
                    if explicit_or_changed && !settled {
                        tokio::time::sleep(Duration::from_millis(250)).await;
                        ensure!(
                            self.metadata(&doc, &target).await? == metadata,
                            PendingFile("Waiting for the rebuild to settle")
                        );
                    }
                    let (max_mb, is_watching) = {
                        let info = doc.info.lock().unwrap();
                        let max_mb = match info.format {
                            DocumentFormat::Markdown => settings.max_mb.min(8),
                            DocumentFormat::Svg => settings.max_mb.min(32),
                            DocumentFormat::Mermaid => settings.max_mb.min(1),
                            _ => settings.max_mb,
                        };
                        (max_mb, info.status == DocumentStatus::Watching)
                    };
                    let announce = explicit_or_changed || !is_watching;
                    let bytes = self
                        .fetch(&doc, &target, max_mb * 1024 * 1024, announce)
                        .await?;
                    let (bytes, hash) = tokio::task::spawn_blocking(move || {
                        let hash: [u8; 32] = Sha256::digest(&bytes).into();
                        (bytes, hash)
                    })
                    .await
                    .context("Snapshot verification failed")?;
                    let duplicate = doc
                        .snapshots
                        .lock()
                        .unwrap()
                        .iter()
                        .find(|(_, s)| s.hash == hash)
                        .map(|(id, s)| (id.clone(), s.valid));
                    if duplicate.is_none() {
                        let snapshot = uuid::Uuid::new_v4().to_string();
                        let path = doc.cache.path().join(&snapshot);
                        tokio::fs::write(&path, bytes).await?;
                        if doc.cancel.is_cancelled() {
                            return Ok::<_, anyhow::Error>(());
                        }
                        doc.snapshots.lock().unwrap().insert(
                            snapshot.clone(),
                            Snapshot {
                                path,
                                hash,
                                leases: 0,
                                valid: None,
                            },
                        );
                        let mut info = doc.info.lock().unwrap();
                        info.revision += 1;
                        info.snapshot = Some(snapshot);
                        info.status = DocumentStatus::Ready;
                        info.detail = "Update ready".into();
                        Self::retire(&doc, &info);
                        drop(info);
                        (self.changed)();
                    } else if let Some((snapshot, valid)) = duplicate {
                        if valid == Some(false) {
                            self.status(
                                &doc,
                                DocumentStatus::Invalid,
                                "The latest revision is still invalid. Keeping the last valid preview."
                                    .into(),
                            );
                        } else {
                            let changed = {
                                let mut info = doc.info.lock().unwrap();
                                if info.confirmed.as_deref() == Some(&snapshot) {
                                    let changed = info.snapshot.as_deref() != Some(&snapshot)
                                        || info.status != DocumentStatus::Watching
                                        || !info.detail.is_empty();
                                    info.snapshot = Some(snapshot);
                                    info.status = DocumentStatus::Watching;
                                    info.detail.clear();
                                    changed
                                } else {
                                    if info.snapshot.as_deref() != Some(&snapshot) {
                                        info.revision += 1;
                                    }
                                    let changed = info.snapshot.as_deref() != Some(&snapshot)
                                        || info.status != DocumentStatus::Ready
                                        || info.detail != "Update ready";
                                    info.snapshot = Some(snapshot);
                                    info.status = DocumentStatus::Ready;
                                    info.detail = "Update ready".into();
                                    changed
                                }
                            };
                            if changed {
                                (self.changed)();
                            }
                        }
                    }
                    previous = Some(metadata);
                    checked = Instant::now();
                    force_verify = false;
                } else if periodic_due {
                    checked = Instant::now();
                }
                Ok::<_, anyhow::Error>(())
            };
            let result = tokio::select! { _ = doc.cancel.cancelled() => break, result = operation => result };
            let delay = match result {
                Ok(()) => {
                    failures = 0;
                    settings.poll_ms
                }
                Err(error) => {
                    failures += 1;
                    // Verify again after recovery, even if a replacement restores the same metadata.
                    force_verify = true;
                    let detail = format!("{error:#}");
                    let terminal = detail.contains("Authentication")
                        || detail.contains("passphrase")
                        || detail.contains("cancelled")
                        || detail.contains("HOST KEY")
                        || detail.contains("Unsupported")
                        || detail.contains("not supported")
                        || detail.contains("Invalid SSH")
                        || crate::bridge::classify_transport_unavailable(&detail);
                    // Rebuild races and server file-status errors do not invalidate SSH authentication.
                    let reconnect = {
                        let mut session = doc.session.lock().await;
                        let reconnect = matches!(target, Target::Remote { .. })
                            && session
                                .as_ref()
                                .is_none_or(|session| session.needs_reconnect(&error));
                        if reconnect {
                            *session = None;
                            *doc.markdown_roots.lock().await = None;
                        }
                        reconnect
                    };
                    if let Some(recent_id) = doc.recent_id.as_deref()
                        && previous.is_none()
                        && doc.info.lock().unwrap().confirmed.is_none()
                        && !terminal
                        && !reconnect
                        && is_missing(&error)
                    {
                        let (doc_id, name) = {
                            let info = doc.info.lock().unwrap();
                            (info.id.clone(), info.name.clone())
                        };
                        self.remove_recent(Some(recent_id));
                        let _ = self.close(&doc_id);
                        self.launch_error(format!(
                            "{name} is no longer available and was removed from Recent files."
                        ));
                        break;
                    }
                    self.status(
                        &doc,
                        if terminal {
                            DocumentStatus::Disconnected
                        } else if reconnect {
                            DocumentStatus::Reconnecting
                        } else if is_pending(&error) {
                            DocumentStatus::Waiting
                        } else {
                            DocumentStatus::Unavailable
                        },
                        detail,
                    );
                    if terminal {
                        tokio::select! { _ = doc.cancel.cancelled() => break, _ = doc.retry.notified() => () }
                        previous = None;
                    }
                    if reconnect {
                        (1000u64 << failures.min(4)).min(15000)
                            + (uuid::Uuid::new_v4().as_bytes()[0] as u64)
                    } else {
                        failures = 0;
                        settings.poll_ms
                    }
                }
            };
            tokio::select! { _ = doc.cancel.cancelled() => break, _ = doc.wake.notified() => { force_verify = true; }, _ = tokio::time::sleep(Duration::from_millis(delay)) => () }
        }
        drop(watcher);
        if let Some(session) = doc.session.lock().await.take() {
            session.close().await;
        }
    }
    pub async fn connect_browser(self: &Arc<Self>, id: String, target: Target) -> Result<Browser> {
        let cancel = CancellationToken::new();
        self.attempts
            .lock()
            .unwrap()
            .insert(id.clone(), cancel.clone());
        let result = tokio::select! {
            _=cancel.cancelled()=>Err(anyhow::anyhow!("Connection cancelled")),
            result=Session::connect(&target,&id,self.broker.clone(),self.trust_file.clone(),&cancel)=>result,
        };
        self.attempts.lock().unwrap().remove(&id);
        if result.is_err() {
            self.broker.cancel(&id);
        }
        let session = result?;
        ensure!(!cancel.is_cancelled(), "Connection cancelled");
        let browser = session.browser(id.clone()).await?;
        self.browsers.lock().unwrap().insert(
            id,
            Arc::new(BrowseSession {
                target,
                session: AsyncMutex::new(Some(session)),
                cancel,
            }),
        );
        Ok(browser)
    }
    pub async fn list_directory(&self, id: &str, path: &str) -> Result<Vec<RemoteEntry>> {
        let browser = self
            .browsers
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .context("Browser connection closed")?;
        let session = browser.session.lock().await;
        session
            .as_ref()
            .context("Connection moved to reader")?
            .list(path)
            .await
    }
    pub async fn open_browsed(self: &Arc<Self>, id: &str, path: &str) -> Result<String> {
        let browser = self
            .browsers
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .context("Browser connection closed")?;
        let mut guard = browser.session.lock().await;
        let active = guard.as_ref().context("Connection already moved")?;
        ensure!(path.starts_with('/'), "Enter an absolute file path");
        let canonical = active.sftp.canonicalize(path).await?;
        ensure!(
            active.metadata(&canonical).await?.is_regular(),
            "Choose a file, not a directory"
        );
        let session = guard.take().unwrap();
        drop(guard);
        let mut target = browser.target.clone();
        if let Target::Remote { path, .. } = &mut target {
            *path = canonical;
        }
        let info =
            match self.open_with_session(&mut target, Some(Arc::new(session)), None, None, None) {
                Ok(info) => {
                    self.browsers.lock().unwrap().remove(id);
                    info
                }
                Err(error) => {
                    if error.downcast_ref::<control::IdInUseError>().is_some() {
                        self.browsers.lock().unwrap().remove(id);
                    }
                    return Err(error);
                }
            };
        Ok(info)
    }
    pub async fn cancel_operation(&self, id: &str) {
        self.broker.cancel(id);
        if let Some(cancel) = self.attempts.lock().unwrap().remove(id) {
            cancel.cancel();
        }
        let browser = self.browsers.lock().unwrap().remove(id);
        if let Some(browser) = browser {
            browser.cancel.cancel();
            if let Some(session) = browser.session.lock().await.take() {
                session.close().await;
            }
        }
    }
    pub fn shutdown(&self) {
        let _transition = self.transition.lock().unwrap();
        if let Some(window) = self.control.get() {
            let _ = window.clear();
        }
        for doc in self.documents.lock().unwrap().iter() {
            doc.cancel.cancel();
            self.broker.cancel(&doc.info.lock().unwrap().id);
        }
        for cancel in self.attempts.lock().unwrap().values() {
            cancel.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn local_file_conditions_have_distinct_recovery_states() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("pending.pdf");
        let app = App::new(
            root.path().join("config"),
            root.path().join("cache"),
            Arc::new(|| {}),
            None,
            None,
        )
        .unwrap();
        app.store.lock().unwrap().settings.poll_ms = 50;
        let id = app
            .open(Target::Local {
                path: path.to_string_lossy().into(),
            })
            .unwrap();
        until(&app, |s| {
            s.document.as_ref().unwrap().status == DocumentStatus::Waiting
        })
        .await;
        std::fs::create_dir(&path).unwrap();
        app.retry(&id).unwrap();
        until(&app, |s| {
            s.document.as_ref().unwrap().status == DocumentStatus::Unavailable
        })
        .await;
        std::fs::remove_dir(&path).unwrap();
        std::fs::write(&path, b"%PDF-1 candidate").unwrap();
        app.retry(&id).unwrap();
        until(&app, |s| {
            s.document.as_ref().unwrap().status == DocumentStatus::Ready
        })
        .await;
        let snapshot = app.state().document.unwrap().snapshot.unwrap();
        app.acknowledge(&id, 1, &snapshot, false, None).unwrap();
        assert_eq!(
            app.state().document.unwrap().status,
            DocumentStatus::Invalid
        );
        app.shutdown();
    }

    #[tokio::test]
    async fn remote_rebuild_errors_preserve_authenticated_session() {
        let root = tempfile::tempdir().unwrap();
        let app = App::new(
            root.path().join("config"),
            root.path().join("cache"),
            Arc::new(|| {}),
            None,
            None,
        )
        .unwrap();
        app.store.lock().unwrap().settings.poll_ms = 50;
        let (session, file, server) = crate::ssh::test_server::connect().await;
        let mut target = Target::Remote {
            host: "127.0.0.1".into(),
            user: Some("fixture".into()),
            port: Some(session.config.port),
            path: "/paper.pdf".into(),
        };
        let id = app
            .open_with_session(&mut target, Some(Arc::new(session)), None, None, None)
            .unwrap();
        until(&app, |s| s.document.as_ref().unwrap().snapshot.is_some()).await;
        let original = app.state().document.unwrap().snapshot.unwrap();
        app.acknowledge(&id, 1, &original, true, None).unwrap();
        let doc = app.document(&id).unwrap();

        // A compiler may unlink the old output before writing its replacement.
        file.lock().unwrap().bytes = None;
        app.retry(&id).unwrap();
        until(&app, |s| {
            s.document.as_ref().unwrap().detail.contains("No such file")
        })
        .await;
        assert_eq!(
            app.state().document.unwrap().status,
            DocumentStatus::Waiting
        );
        assert!(doc.session.lock().await.is_some());
        assert_eq!(
            app.snapshot(&id, &original).await.unwrap(),
            b"%PDF-1 initial"
        );
        file.lock().unwrap().bytes = Some(b"%PDF-1 initial".to_vec());
        app.retry(&id).unwrap();
        until(&app, |s| {
            s.document.as_ref().unwrap().status == DocumentStatus::Watching
        })
        .await;

        // Metadata can also change between the two settle checks.
        {
            let mut file = file.lock().unwrap();
            file.bytes = Some(b"%PDF-1 compiling".to_vec());
            file.unstable = true;
        }
        app.retry(&id).unwrap();
        until(&app, |s| {
            s.document
                .as_ref()
                .unwrap()
                .detail
                .contains("rebuild to settle")
        })
        .await;
        assert!(doc.session.lock().await.is_some());

        // Replacing the output during download must retain the session too.
        {
            let mut file = file.lock().unwrap();
            file.unstable = false;
            file.replace_on_read = true;
        }
        app.retry(&id).unwrap();
        until(&app, |s| {
            s.document
                .as_ref()
                .unwrap()
                .detail
                .contains("changed during transfer")
        })
        .await;
        assert!(doc.session.lock().await.is_some());
        until(&app, |s| s.document.as_ref().unwrap().revision == 2).await;
        let updated = app.state().document.unwrap().snapshot.unwrap();
        assert_eq!(
            app.snapshot(&id, &updated).await.unwrap(),
            b"%PDF-1 replacement during transfer"
        );
        assert_eq!(file.lock().unwrap().authentications, 1);
        assert!(app.broker.list().is_empty());

        // A genuine transport loss still invalidates the session for reconnect.
        doc.session.lock().await.as_ref().unwrap().close().await;
        app.retry(&id).unwrap();
        until(&app, |s| {
            s.document.as_ref().unwrap().status == DocumentStatus::Reconnecting
        })
        .await;
        assert!(doc.session.lock().await.is_none());
        app.shutdown();
        server.abort();
    }

    #[test]
    fn only_a_file_untouched_for_a_while_is_settled() {
        let now = UNIX_EPOCH + Duration::from_secs(1_000);
        let modified = |seconds: u64| Duration::from_secs(seconds).as_nanos() as u64;

        assert!(is_settled(modified(900), now));
        assert!(is_settled(modified(995), now));
        assert!(!is_settled(modified(996), now));
        assert!(!is_settled(modified(1_000), now));
        assert!(!is_settled(modified(1_100), now));
    }

    async fn until(app: &App, ready: impl Fn(&State) -> bool) {
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                if ready(&app.state()) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
    }
    #[test]
    fn page_colors_reach_other_windows_and_outlast_a_stale_preferences_save() {
        let root = tempfile::tempdir().unwrap();
        let open = || {
            App::new(
                root.path().join("config"),
                root.path().join("cache"),
                Arc::new(|| {}),
                None,
                None,
            )
            .unwrap()
        };
        let (app, other_window) = (open(), open());
        let before = app.state().settings;
        assert_eq!(before.page_colors, "original");

        other_window.set_page_colors("night".into()).unwrap();
        assert_eq!(app.state().settings.page_colors, "night");

        // Preferences copied before the change must not undo it.
        app.settings(before).unwrap();
        assert_eq!(other_window.state().settings.page_colors, "night");

        assert!(app.set_page_colors("invert".into()).is_err());
        assert_eq!(app.state().settings.page_colors, "night");
    }
    #[test]
    fn a_page_color_change_is_announced_to_other_windows() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let root = tempfile::tempdir().unwrap();
        let open = |changed: Arc<dyn Fn() + Send + Sync>| {
            App::new(
                root.path().join("config"),
                root.path().join("cache"),
                changed,
                None,
                None,
            )
            .unwrap()
        };
        let announced = Arc::new(AtomicUsize::new(0));
        let count = announced.clone();
        let _other_window = open(Arc::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
        }));
        let app = open(Arc::new(|| {}));

        app.set_page_colors("night".into()).unwrap();
        for _ in 0..500 {
            if announced.load(Ordering::Relaxed) > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(announced.load(Ordering::Relaxed), 1);
    }
    #[tokio::test]
    async fn snapshots_survive_failure_and_replacement_cancels_old_document() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let root = tempfile::tempdir().unwrap();
        let a = root.path().join("a.pdf");
        let b = root.path().join("b.pdf");
        std::fs::write(&a, b"%PDF-1 good first").unwrap();
        std::fs::write(&b, b"%PDF-1 another").unwrap();
        let updates = Arc::new(AtomicUsize::new(0));
        let recents_changed = {
            let updates = updates.clone();
            Arc::new(move || {
                updates.fetch_add(1, Ordering::Relaxed);
            })
        };
        let other_window = App::new(
            root.path().join("config"),
            root.path().join("cache"),
            Arc::new(|| {}),
            None,
            None,
        )
        .unwrap();
        let app = App::new(
            root.path().join("config"),
            root.path().join("cache"),
            Arc::new(|| {}),
            Some(recents_changed),
            None,
        )
        .unwrap();
        let first = app
            .open(Target::Local {
                path: a.to_string_lossy().into(),
            })
            .unwrap();
        until(&app, |s| {
            s.document.as_ref().is_some_and(|d| d.snapshot.is_some())
        })
        .await;
        let snapshot = app.state().document.unwrap().snapshot.unwrap();
        assert_eq!(updates.load(Ordering::Relaxed), 0);
        app.acknowledge(&first, 1, &snapshot, true, None).unwrap();
        assert_eq!(updates.load(Ordering::Relaxed), 1);
        assert_eq!(other_window.recents()[0].name, "a.pdf");
        app.update_view(&first, View::default()).unwrap();
        app.remove_recent(Some("missing-id"));
        std::fs::write(&a, b"invalid replacement").unwrap();
        app.retry(&first).unwrap();
        until(&app, |s| s.document.as_ref().unwrap().revision == 2).await;
        let changed = app.state().document.unwrap().snapshot.unwrap();
        app.acknowledge(&first, 1, &changed, false, None).unwrap();
        assert_eq!(
            app.snapshot(&first, &snapshot).await.unwrap(),
            b"%PDF-1 good first"
        );
        let second = app
            .open(Target::Local {
                path: b.to_string_lossy().into(),
            })
            .unwrap();
        assert_eq!(app.state().document.unwrap().id, second);
        assert!(app.snapshot(&second, &snapshot).await.is_err());
        assert!(app.acknowledge(&first, 1, &changed, true, None).is_err());
        app.close(&second).unwrap();
        assert!(app.state().document.is_none());
        assert_eq!(updates.load(Ordering::Relaxed), 1);
        app.remove_recent(None);
        assert_eq!(updates.load(Ordering::Relaxed), 2);
        assert!(other_window.recents().is_empty());
        app.shutdown();
    }

    #[tokio::test]
    async fn opening_deleted_local_recent_removes_it_and_notifies_jump_list() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("gone.pdf");
        std::fs::write(&file, b"%PDF-1 temporary").unwrap();
        let updates = Arc::new(AtomicUsize::new(0));
        let recents_changed = {
            let updates = updates.clone();
            Arc::new(move || {
                updates.fetch_add(1, Ordering::Relaxed);
            }) as Changed
        };
        let app = App::new(
            root.path().join("config"),
            root.path().join("cache"),
            Arc::new(|| {}),
            Some(recents_changed),
            None,
        )
        .unwrap();
        let doc_id = app
            .open(Target::Local {
                path: file.to_string_lossy().into(),
            })
            .unwrap();
        until(&app, |s| {
            s.document.as_ref().is_some_and(|d| d.snapshot.is_some())
        })
        .await;
        let snapshot = app.state().document.unwrap().snapshot.unwrap();
        app.acknowledge(&doc_id, 1, &snapshot, true, None).unwrap();
        app.close(&doc_id).unwrap();
        let recent_id = app.recents()[0].id.clone();
        assert_eq!(updates.load(Ordering::Relaxed), 1);

        std::fs::remove_file(&file).unwrap();
        let err = app.open_recent(&recent_id).unwrap_err();
        assert!(err.to_string().contains("removed from Recent files"));
        assert!(app.recents().is_empty());
        assert!(app.state().document.is_none());
        assert_eq!(updates.load(Ordering::Relaxed), 2);
        app.shutdown();
    }

    #[tokio::test]
    async fn opening_deleted_remote_recent_removes_it_and_returns_home() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let root = tempfile::tempdir().unwrap();
        let updates = Arc::new(AtomicUsize::new(0));
        let recents_changed = {
            let updates = updates.clone();
            Arc::new(move || {
                updates.fetch_add(1, Ordering::Relaxed);
            }) as Changed
        };
        let app = App::new(
            root.path().join("config"),
            root.path().join("cache"),
            Arc::new(|| {}),
            Some(recents_changed),
            None,
        )
        .unwrap();
        app.store.lock().unwrap().settings.poll_ms = 50;

        let (session, file, server) = crate::ssh::test_server::connect().await;
        let mut target = Target::Remote {
            host: "127.0.0.1".into(),
            user: Some("fixture".into()),
            port: Some(session.config.port),
            path: "/gone.pdf".into(),
        };
        let doc_id = app
            .open_with_session(&mut target, Some(Arc::new(session)), None, None, None)
            .unwrap();
        until(&app, |s| {
            s.document.as_ref().is_some_and(|d| d.snapshot.is_some())
        })
        .await;
        let snapshot = app.state().document.unwrap().snapshot.unwrap();
        app.acknowledge(&doc_id, 1, &snapshot, true, None).unwrap();
        app.close(&doc_id).unwrap();
        let recent_id = app.recents()[0].id.clone();
        assert_eq!(updates.load(Ordering::Relaxed), 1);
        server.abort();

        let (session2, file2, server2) = crate::ssh::test_server::connect().await;
        file2.lock().unwrap().bytes = None;
        drop(file);
        app.mutate_store(|store| {
            if let Target::Remote { port, .. } = &mut store.recents[0].target {
                *port = Some(session2.config.port);
            }
        });
        app.open_recent_with_session(&recent_id, Some(session2))
            .unwrap();
        until(&app, |s| {
            s.document.is_none()
                && s.recents.is_empty()
                && s.warning
                    .as_deref()
                    .is_some_and(|w| w.contains("removed from Recent files"))
        })
        .await;
        assert_eq!(updates.load(Ordering::Relaxed), 2);
        app.shutdown();
        server2.abort();
    }

    #[tokio::test]
    async fn idle_periodic_verification_does_not_emit_spurious_state_changes() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("steady.md");
        std::fs::write(&file, b"# Steady\n\nContent\n").unwrap();
        let changed_events = Arc::new(AtomicUsize::new(0));
        let on_changed = {
            let changed_events = changed_events.clone();
            Arc::new(move || {
                changed_events.fetch_add(1, Ordering::Relaxed);
            }) as Changed
        };
        let app = App::new(
            root.path().join("config"),
            root.path().join("cache"),
            on_changed,
            None,
            None,
        )
        .unwrap();
        {
            let mut store = app.store.lock().unwrap();
            store.settings.poll_ms = 50;
            store.settings.verify_ms = 100;
        }
        let doc_id = app
            .open(Target::Local {
                path: file.to_string_lossy().into(),
            })
            .unwrap();
        until(&app, |s| {
            s.document.as_ref().is_some_and(|d| d.snapshot.is_some())
        })
        .await;
        let snapshot = app.state().document.unwrap().snapshot.unwrap();
        app.acknowledge(&doc_id, 1, &snapshot, true, None).unwrap();
        {
            let mut store = app.store.lock().unwrap();
            store.settings.poll_ms = 50;
            store.settings.verify_ms = 100;
        }

        let events_after_confirm = changed_events.load(Ordering::Relaxed);
        tokio::time::sleep(Duration::from_millis(350)).await;
        assert_eq!(
            changed_events.load(Ordering::Relaxed),
            events_after_confirm,
            "unchanged periodic verify should not emit state-changed events"
        );
        assert_eq!(
            app.state().document.unwrap().status,
            DocumentStatus::Watching
        );

        // Unchanged update_view should be a no-op without rewriting settings.json.
        let config_path = root.path().join("config").join("settings.json");
        let before_stamp = file_stamp(&config_path);
        app.update_view(&doc_id, View::default()).unwrap();
        assert_eq!(file_stamp(&config_path), before_stamp);

        app.shutdown();
    }

    #[tokio::test]
    async fn reopening_waits_for_the_view_being_saved() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("a.pdf");
        std::fs::write(&path, b"%PDF-1 good").unwrap();
        let target = Target::Local {
            path: path.to_string_lossy().into(),
        };
        let app = App::new(
            root.path().join("config"),
            root.path().join("cache"),
            Arc::new(|| {}),
            None,
            None,
        )
        .unwrap();
        let id = app.open(target.clone()).unwrap();
        until(&app, |s| {
            s.document.as_ref().is_some_and(|d| d.snapshot.is_some())
        })
        .await;
        let snapshot = app.state().document.unwrap().snapshot.unwrap();
        app.acknowledge(&id, 1, &snapshot, true, None).unwrap();

        // Another window is writing the settings, so the save below has to wait for it.
        let (locked, is_locked) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let config_file = app.config_file.clone();
        let writer = std::thread::spawn(move || {
            persistence::update_if(&config_file, |_| {
                locked.send(()).unwrap();
                released.recv().unwrap();
                false
            })
            .unwrap();
        });
        is_locked.recv().unwrap();
        let save = {
            let (app, id) = (app.clone(), id.clone());
            tokio::task::spawn_blocking(move || {
                app.update_view(
                    &id,
                    View {
                        page: 3,
                        ..View::default()
                    },
                )
            })
        };
        until(&app, |s| s.document.as_ref().unwrap().view.page == 3).await;
        app.close(&id).unwrap();
        let reopen = {
            let app = app.clone();
            tokio::task::spawn_blocking(move || app.open(target))
        };
        tokio::time::sleep(Duration::from_millis(100)).await;
        release.send(()).unwrap();
        writer.join().unwrap();
        save.await.unwrap().unwrap();
        reopen.await.unwrap().unwrap();
        assert_eq!(app.state().document.unwrap().view.page, 3);

        app.shutdown();
    }
}
