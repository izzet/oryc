//! Durable per-document user and agent comments persisted under `~/.oryc/comments/`.

use crate::{
    Target,
    control::{Anchor, Rectangle},
    launch,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;

pub const SCHEMA_VERSION: u32 = 1;
const MAX_BODY_BYTES: usize = 4000;
const MAX_QUOTE_BYTES: usize = 2000;
const MAX_CONTEXT_BYTES: usize = 400;
const PERCENT_EPSILON: f64 = 0.01;
const WAIT_POLL_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommentStatus {
    Open,
    Resolved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommentAuthor {
    User,
    Agent,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PercentRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl PercentRect {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.x.is_finite()
                && self.y.is_finite()
                && self.width.is_finite()
                && self.height.is_finite(),
            "PDF rectangle coordinates must be finite numbers"
        );
        ensure!(
            self.width > 0.0 && self.height > 0.0,
            "PDF rectangle dimensions must be positive"
        );
        ensure!(
            self.x >= 0.0
                && self.y >= 0.0
                && self.x + self.width <= 100.0 + PERCENT_EPSILON
                && self.y + self.height <= 100.0 + PERCENT_EPSILON,
            "Use a rectangle inside the PDF page (0–100 percent)"
        );
        Ok(())
    }

    fn to_u32_rect(self) -> Rectangle {
        let x = self.x.floor().clamp(0.0, 99.0) as u32;
        let y = self.y.floor().clamp(0.0, 99.0) as u32;
        let right = (self.x + self.width).ceil().clamp(1.0, 100.0) as u32;
        let bottom = (self.y + self.height).ceil().clamp(1.0, 100.0) as u32;
        Rectangle {
            x,
            y,
            width: right.saturating_sub(x).max(1),
            height: bottom.saturating_sub(y).max(1),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommentAnchor {
    Image {
        rect: Rectangle,
    },
    Pdf {
        page: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rect: Option<PercentRect>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rects: Vec<PercentRect>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        quote: Option<String>,
        /// Text just before and after the quote, to tell repeats apart.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prefix: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        suffix: Option<String>,
    },
    Markdown {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        heading: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        quote: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        occurrence: Option<u32>,
    },
}

impl CommentAnchor {
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Image { rect } => ensure!(
                rect.width > 0 && rect.height > 0,
                "Image comment rectangle dimensions must be positive"
            ),
            Self::Pdf {
                page,
                rect,
                rects,
                quote,
                prefix,
                suffix,
            } => {
                ensure!(*page > 0, "PDF pages start at 1");
                for context in [prefix, suffix].into_iter().flatten() {
                    ensure!(
                        context.len() <= MAX_CONTEXT_BYTES,
                        "Quote context must be at most {MAX_CONTEXT_BYTES} bytes"
                    );
                }
                if let Some(rect) = rect {
                    rect.validate()?;
                }
                for segment in rects {
                    segment.validate()?;
                }
                if let Some(quote) = quote {
                    validate_quote(quote)?;
                }
            }
            Self::Markdown {
                heading,
                quote,
                occurrence,
            } => {
                let has_heading = heading
                    .as_deref()
                    .is_some_and(|value| !value.trim().is_empty());
                let has_quote = quote
                    .as_deref()
                    .is_some_and(|value| !value.trim().is_empty());
                ensure!(
                    has_heading || has_quote,
                    "Markdown comments require a heading or selected text quote"
                );
                if let Some(quote) = quote {
                    validate_quote(quote)?;
                }
                ensure!(
                    occurrence.is_none_or(|value| value > 0),
                    "Quote occurrence index starts at 1"
                );
            }
        }
        Ok(())
    }

    /// Converts a comment anchor to a navigation target for jumping to it in the desktop viewer.
    pub fn to_navigation_anchor(&self) -> Option<Anchor> {
        match self {
            Self::Image { rect } => Some(Anchor::Image { rect: rect.clone() }),
            Self::Pdf {
                page, rect, rects, ..
            } => {
                let bounds = (*rect).or_else(|| union_percent_rects(rects));
                Some(Anchor::Pdf {
                    page: *page,
                    rect: bounds.map(PercentRect::to_u32_rect),
                })
            }
            Self::Markdown { heading, .. } => heading
                .as_ref()
                .filter(|value| !value.trim().is_empty())
                .map(|heading| Anchor::Markdown {
                    heading: heading.clone(),
                }),
        }
    }
}

fn union_percent_rects(rects: &[PercentRect]) -> Option<PercentRect> {
    let first = rects.first()?;
    let mut min_x = first.x;
    let mut min_y = first.y;
    let mut max_x = first.x + first.width;
    let mut max_y = first.y + first.height;
    for rect in &rects[1..] {
        min_x = min_x.min(rect.x);
        min_y = min_y.min(rect.y);
        max_x = max_x.max(rect.x + rect.width);
        max_y = max_y.max(rect.y + rect.height);
    }
    Some(PercentRect {
        x: min_x,
        y: min_y,
        width: (max_x - min_x).max(0.01),
        height: (max_y - min_y).max(0.01),
    })
}

fn validate_text(value: &str, max_bytes: usize, label: &str) -> Result<()> {
    let trimmed = value.trim();
    ensure!(!trimmed.is_empty(), "{label} cannot be empty");
    ensure!(
        value.len() <= max_bytes,
        "{label} must be at most {max_bytes} bytes"
    );
    Ok(())
}

fn validate_quote(value: &str) -> Result<()> {
    validate_text(value, MAX_QUOTE_BYTES, "Quoted text")
}

fn validate_body(value: &str) -> Result<()> {
    validate_text(value, MAX_BODY_BYTES, "Comment message")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentReply {
    pub id: String,
    pub author: CommentAuthor,
    pub body: String,
    pub created_at: u64,
}

/// Where a comment was first put, kept once it has been pointed elsewhere.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommentMove {
    /// Who moved it last.
    pub by: CommentAuthor,
    pub at: u64,
    pub from: CommentAnchor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    pub id: String,
    pub status: CommentStatus,
    pub author: CommentAuthor,
    pub anchor: CommentAnchor,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved: Option<CommentMove>,
    pub body: String,
    pub created_at: u64,
    pub updated_at: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<CommentReply>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommentDocumentStore {
    pub schema_version: u32,
    pub target: Target,
    #[serde(default)]
    pub comments: Vec<Comment>,
}

impl CommentDocumentStore {
    fn empty(target: &Target) -> Self {
        let mut normalized = target.clone();
        launch::canonicalize_target(&mut normalized);
        Self {
            schema_version: SCHEMA_VERSION,
            target: normalized,
            comments: Vec::new(),
        }
    }
}

pub fn directory(home_dir: &Path) -> PathBuf {
    home_dir.join("comments")
}

pub fn store_path(comments_dir: &Path, target: &Target) -> PathBuf {
    let digest = launch::target_digest(target);
    let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    comments_dir.join(format!("{hex}.json"))
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn next_prefixed_id<'a>(existing: impl Iterator<Item = &'a str>, prefix: &str) -> String {
    let max_num = existing
        .filter_map(|id| id.strip_prefix(prefix)?.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    format!("{prefix}{}", max_num + 1)
}

fn read_store(path: &Path, target: &Target) -> Result<CommentDocumentStore> {
    match fs::read(path) {
        Ok(bytes) => {
            let store: CommentDocumentStore = serde_json::from_slice(&bytes)?;
            ensure!(
                store.schema_version == SCHEMA_VERSION,
                "Unsupported comment store schema version {}",
                store.schema_version
            );
            Ok(store)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(CommentDocumentStore::empty(target))
        }
        Err(error) => Err(error.into()),
    }
}

fn write_store(path: &Path, store: &CommentDocumentStore) -> Result<()> {
    let parent = path.parent().context("Missing comments directory")?;
    fs::create_dir_all(parent)?;
    let mut temp = NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(&mut temp, store)?;
    temp.write_all(b"\n")?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

pub fn load(comments_dir: &Path, target: &Target) -> Result<Vec<Comment>> {
    let path = store_path(comments_dir, target);
    // Windows can refuse to replace a file while it is read, so keep writers out.
    let _lock = match File::open(path.with_extension("lock")) {
        Ok(lock) => {
            lock.lock_shared()?;
            Some(lock)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    Ok(read_store(&path, target)?.comments)
}

/// Returns the open comments where the user wrote last, so an agent owes an
/// answer. Blocks until there is at least one.
pub fn wait_for_user(
    comments_dir: &Path,
    target: &Target,
    timeout: Duration,
) -> Result<Vec<Comment>> {
    let deadline = Instant::now() + timeout;
    loop {
        let mut comments = load(comments_dir, target)?;
        comments.retain(|comment| {
            let last_author = comment
                .replies
                .last()
                .map_or(comment.author, |reply| reply.author);
            comment.status == CommentStatus::Open && last_author == CommentAuthor::User
        });
        if !comments.is_empty() {
            return Ok(comments);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        ensure!(
            !remaining.is_zero(),
            "Timed out waiting for a comment from the user"
        );
        thread::sleep(WAIT_POLL_INTERVAL.min(remaining));
    }
}

fn mutate<T>(
    comments_dir: &Path,
    target: &Target,
    action: impl FnOnce(&mut CommentDocumentStore) -> Result<T>,
) -> Result<(T, Vec<Comment>)> {
    fs::create_dir_all(comments_dir)?;
    let path = store_path(comments_dir, target);
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path.with_extension("lock"))?;
    lock.lock()?;
    let mut store = read_store(&path, target)?;
    let output = action(&mut store)?;
    write_store(&path, &store)?;
    Ok((output, store.comments))
}

pub fn add(
    comments_dir: &Path,
    target: &Target,
    author: CommentAuthor,
    anchor: CommentAnchor,
    body: String,
) -> Result<(Comment, Vec<Comment>)> {
    anchor.validate()?;
    validate_body(&body)?;
    mutate(comments_dir, target, |store| {
        let now = now_millis();
        let comment = Comment {
            id: next_prefixed_id(store.comments.iter().map(|row| row.id.as_str()), "c"),
            status: CommentStatus::Open,
            author,
            anchor,
            moved: None,
            body: body.trim().to_owned(),
            created_at: now,
            updated_at: now,
            replies: Vec::new(),
        };
        store.comments.push(comment.clone());
        Ok(comment)
    })
}

pub fn reply(
    comments_dir: &Path,
    target: &Target,
    comment_id: &str,
    author: CommentAuthor,
    body: String,
) -> Result<(Comment, Vec<Comment>)> {
    validate_body(&body)?;
    mutate(comments_dir, target, |store| {
        let Some(comment) = store.comments.iter_mut().find(|row| row.id == comment_id) else {
            bail!("No comment with ID '{comment_id}'");
        };
        let now = now_millis();
        let reply = CommentReply {
            id: next_prefixed_id(comment.replies.iter().map(|row| row.id.as_str()), "r"),
            author,
            body: body.trim().to_owned(),
            created_at: now,
        };
        comment.replies.push(reply);
        comment.updated_at = now;
        Ok(comment.clone())
    })
}

/// Points a comment at another place in the same kind of document. What it
/// says and where it was first put are kept.
pub fn relocate(
    comments_dir: &Path,
    target: &Target,
    comment_id: &str,
    author: CommentAuthor,
    anchor: CommentAnchor,
) -> Result<(Comment, Vec<Comment>)> {
    anchor.validate()?;
    mutate(comments_dir, target, |store| {
        let Some(comment) = store.comments.iter_mut().find(|row| row.id == comment_id) else {
            bail!("No comment with ID '{comment_id}'");
        };
        ensure!(
            std::mem::discriminant(&comment.anchor) == std::mem::discriminant(&anchor),
            "A comment can only move within the kind of document it was made on"
        );
        let now = now_millis();
        let from = match comment.moved.take() {
            Some(moved) => moved.from,
            None => comment.anchor.clone(),
        };
        comment.moved = (anchor != from).then_some(CommentMove {
            by: author,
            at: now,
            from,
        });
        comment.anchor = anchor;
        comment.updated_at = now;
        Ok(comment.clone())
    })
}

pub fn set_status(
    comments_dir: &Path,
    target: &Target,
    comment_id: &str,
    status: CommentStatus,
) -> Result<(Comment, Vec<Comment>)> {
    mutate(comments_dir, target, |store| {
        let Some(comment) = store.comments.iter_mut().find(|row| row.id == comment_id) else {
            bail!("No comment with ID '{comment_id}'");
        };
        comment.status = status;
        comment.updated_at = now_millis();
        Ok(comment.clone())
    })
}

pub fn delete(
    comments_dir: &Path,
    target: &Target,
    comment_id: &str,
) -> Result<((), Vec<Comment>)> {
    mutate(comments_dir, target, |store| {
        let before = store.comments.len();
        store.comments.retain(|row| row.id != comment_id);
        ensure!(
            store.comments.len() < before,
            "No comment with ID '{comment_id}'"
        );
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_reply_resolve_reopen_delete_and_never_reuse_ids() {
        let dir = tempfile::tempdir().unwrap();
        let target = Target::Remote {
            host: "devbox".into(),
            path: "/work/plot.png".into(),
            user: None,
            port: None,
        };
        let anchor = CommentAnchor::Image {
            rect: Rectangle {
                x: 10,
                y: 20,
                width: 30,
                height: 40,
            },
        };

        let (c1, list1) = add(
            dir.path(),
            &target,
            CommentAuthor::User,
            anchor.clone(),
            "Legend overlaps curve".into(),
        )
        .unwrap();
        assert_eq!(c1.id, "c1");
        assert_eq!(c1.status, CommentStatus::Open);
        assert_eq!(list1.len(), 1);

        let (replied, _) = reply(
            dir.path(),
            &target,
            "c1",
            CommentAuthor::Agent,
            "Moved legend".into(),
        )
        .unwrap();
        assert_eq!(replied.replies.len(), 1);
        assert_eq!(replied.replies[0].id, "r1");

        let (resolved, _) = set_status(dir.path(), &target, "c1", CommentStatus::Resolved).unwrap();
        assert_eq!(resolved.status, CommentStatus::Resolved);

        let (reopened, _) = set_status(dir.path(), &target, "c1", CommentStatus::Open).unwrap();
        assert_eq!(reopened.status, CommentStatus::Open);

        let (c2, _) = add(
            dir.path(),
            &target,
            CommentAuthor::User,
            anchor.clone(),
            "Axis label too small".into(),
        )
        .unwrap();
        assert_eq!(c2.id, "c2");

        delete(dir.path(), &target, "c1").unwrap();
        let (c3, final_list) = add(
            dir.path(),
            &target,
            CommentAuthor::Agent,
            anchor,
            "Third note".into(),
        )
        .unwrap();
        assert_eq!(c3.id, "c3");
        assert_eq!(final_list.len(), 2);
        assert_eq!(load(dir.path(), &target).unwrap(), final_list);
    }

    #[test]
    fn moving_keeps_the_words_and_where_the_comment_was_first_put() {
        let dir = tempfile::tempdir().unwrap();
        let target = Target::Local {
            path: "C:/docs/report.md".into(),
        };
        let quoting = |text: &str| CommentAnchor::Markdown {
            heading: None,
            quote: Some(text.into()),
            occurrence: None,
        };
        let (added, _) = add(
            dir.path(),
            &target,
            CommentAuthor::User,
            quoting("grows linearly"),
            "Is this linear?".into(),
        )
        .unwrap();
        let shift = |anchor, author| relocate(dir.path(), &target, "c1", author, anchor);

        let (first, _) = shift(quoting("stays flat"), CommentAuthor::Agent).unwrap();
        assert_eq!(first.anchor, quoting("stays flat"));
        assert_eq!(first.body, added.body);
        assert_eq!(first.author, CommentAuthor::User);
        assert_eq!(first.moved.unwrap().from, quoting("grows linearly"));

        let (second, list) = shift(quoting("rises sharply"), CommentAuthor::User).unwrap();
        let moved = second.moved.unwrap();
        assert_eq!(moved.from, quoting("grows linearly"));
        assert_eq!(moved.by, CommentAuthor::User);
        assert_eq!(load(dir.path(), &target).unwrap(), list);

        let (back, _) = shift(quoting("grows linearly"), CommentAuthor::User).unwrap();
        assert_eq!(back.moved, None);

        let image = CommentAnchor::Image {
            rect: Rectangle {
                x: 0,
                y: 0,
                width: 5,
                height: 5,
            },
        };
        assert!(shift(image, CommentAuthor::Agent).is_err());
    }

    #[test]
    fn canonicalizes_local_targets_to_same_comment_file() {
        let dir = tempfile::tempdir().unwrap();
        let comments_dir = dir.path().join("comments");
        let work = dir.path().join("work");
        let sub = work.join("sub");
        fs::create_dir_all(&sub).unwrap();
        let file = work.join("paper.pdf");
        fs::write(&file, b"%PDF-1.4").unwrap();

        let direct = launch::parse("paper.pdf", &work).unwrap();
        let relative = launch::parse("./sub/../paper.pdf", &work).unwrap();
        assert_eq!(
            store_path(&comments_dir, &direct),
            store_path(&comments_dir, &relative)
        );

        let anchor = CommentAnchor::Pdf {
            page: 2,
            rect: Some(PercentRect {
                x: 12.5,
                y: 25.0,
                width: 30.25,
                height: 10.5,
            }),
            rects: vec![],
            quote: Some("important sentence".into()),
            prefix: None,
            suffix: None,
        };
        add(
            &comments_dir,
            &direct,
            CommentAuthor::User,
            anchor,
            "Clarify this claim".into(),
        )
        .unwrap();
        assert_eq!(load(&comments_dir, &relative).unwrap().len(), 1);
    }

    #[test]
    fn rejects_invalid_anchors_and_empty_bodies() {
        let dir = tempfile::tempdir().unwrap();
        let target = Target::Local {
            path: "C:/docs/report.md".into(),
        };
        assert!(
            add(
                dir.path(),
                &target,
                CommentAuthor::User,
                CommentAnchor::Markdown {
                    heading: None,
                    quote: None,
                    occurrence: None,
                },
                "Missing anchor".into(),
            )
            .is_err()
        );
        assert!(
            add(
                dir.path(),
                &target,
                CommentAuthor::User,
                CommentAnchor::Markdown {
                    heading: Some("Intro".into()),
                    quote: None,
                    occurrence: None,
                },
                "   ".into(),
            )
            .is_err()
        );
        assert!(
            CommentAnchor::Pdf {
                page: 1,
                rect: Some(PercentRect {
                    x: 95.0,
                    y: 0.0,
                    width: 10.0,
                    height: 5.0,
                }),
                rects: vec![],
                quote: None,
                prefix: None,
                suffix: None,
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn concurrent_adds_do_not_drop_comments() {
        let dir = tempfile::tempdir().unwrap();
        let comments_dir = dir.path().join("comments");
        let target = Target::Remote {
            host: "devbox".into(),
            path: "/work/concurrent.png".into(),
            user: None,
            port: None,
        };
        let anchor = CommentAnchor::Image {
            rect: Rectangle {
                x: 0,
                y: 0,
                width: 5,
                height: 5,
            },
        };
        std::thread::scope(|scope| {
            for worker in 0..8 {
                let comments_dir = comments_dir.clone();
                let target = target.clone();
                let anchor = anchor.clone();
                scope.spawn(move || {
                    for step in 0..5 {
                        add(
                            &comments_dir,
                            &target,
                            CommentAuthor::Agent,
                            anchor.clone(),
                            format!("worker {worker} step {step}"),
                        )
                        .unwrap();
                    }
                });
            }
        });
        assert_eq!(load(&comments_dir, &target).unwrap().len(), 40);
    }

    #[test]
    fn waits_until_the_user_has_the_last_word_on_an_open_comment() {
        let dir = tempfile::tempdir().unwrap();
        let target = Target::Local {
            path: "C:/docs/chart.png".into(),
        };
        let anchor = CommentAnchor::Image {
            rect: Rectangle {
                x: 0,
                y: 0,
                width: 5,
                height: 5,
            },
        };
        let waiting = |timeout| {
            wait_for_user(dir.path(), &target, timeout)
                .map(|rows| rows.into_iter().map(|row| row.id).collect::<Vec<_>>())
        };
        let note = |author| add(dir.path(), &target, author, anchor.clone(), "Note".into());
        let answer = |id, author| reply(dir.path(), &target, id, author, "Reply".into());

        assert!(waiting(Duration::ZERO).is_err());
        note(CommentAuthor::Agent).unwrap();
        assert!(waiting(Duration::ZERO).is_err());

        note(CommentAuthor::User).unwrap();
        assert_eq!(waiting(Duration::ZERO).unwrap(), ["c2"]);
        answer("c2", CommentAuthor::Agent).unwrap();
        assert!(waiting(Duration::ZERO).is_err());
        answer("c1", CommentAuthor::User).unwrap();
        assert_eq!(waiting(Duration::ZERO).unwrap(), ["c1"]);
        set_status(dir.path(), &target, "c1", CommentStatus::Resolved).unwrap();
        assert!(waiting(Duration::ZERO).is_err());

        std::thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(200));
                answer("c2", CommentAuthor::User).unwrap();
            });
            assert_eq!(waiting(Duration::from_secs(10)).unwrap(), ["c2"]);
        });
    }
}
