use crate::WindowRegistry;
use oryc_core::{DocumentFormat, Recent, Target};
use std::{
    borrow::Cow, collections::HashSet, fs::OpenOptions, os::windows::ffi::OsStrExt, path::PathBuf,
    sync::Mutex,
};
use tauri::{AppHandle, Manager};
use windows::{
    Win32::{
        Foundation::E_ACCESSDENIED,
        Storage::EnhancedStorage::PKEY_Title,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize, StructuredStorage::PROPVARIANT,
        },
        UI::Shell::{
            Common::{IObjectArray, IObjectCollection},
            DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
            PropertiesSystem::IPropertyStore,
            ShellLink,
        },
    },
    core::{HSTRING, Interface, PCWSTR, Result, w},
};

const MAX_ENTRIES: usize = 8;

#[derive(PartialEq)]
struct Entry {
    arguments: String,
    title: String,
    icon: i32,
}

pub struct State {
    previous: Mutex<Option<Vec<Entry>>>,
    lock_path: PathBuf,
    worker: Mutex<Option<std::sync::mpsc::SyncSender<()>>>,
}

impl State {
    pub fn new(lock_path: PathBuf) -> Self {
        Self {
            previous: Mutex::new(None),
            lock_path,
            worker: Mutex::new(None),
        }
    }
}

pub fn schedule(app: &AppHandle) {
    let state = app.state::<State>();
    let sender = {
        let mut worker = state.worker.lock().unwrap();
        if let Some(tx) = worker.as_ref() {
            tx.clone()
        } else {
            let (tx, rx) = std::sync::mpsc::sync_channel::<()>(1);
            let handle = app.clone();
            let _ = std::thread::Builder::new()
                .name("oryc-jump-list".into())
                .spawn(move || {
                    while rx.recv().is_ok() {
                        sync(&handle);
                    }
                });
            *worker = Some(tx.clone());
            tx
        }
    };
    let _ = sender.try_send(());
}

fn sync(handle: &AppHandle) {
    let state = handle.state::<State>();
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&state.lock_path)
        .and_then(|file| {
            file.lock()?;
            Ok(file)
        });
    let _lock = match lock {
        Ok(lock) => lock,
        Err(error) => {
            eprintln!("Could not lock Jump List: {error}");
            return;
        }
    };
    // Read after taking the lock so an older notification cannot overwrite a newer list.
    let Ok(session) = handle.state::<WindowRegistry>().get(crate::MAIN_WINDOW) else {
        return;
    };
    let recents = session.service.recents();
    let entries = entries(&recents);
    let mut previous = state.previous.lock().unwrap();
    if previous.as_ref() != Some(&entries) {
        match publish(&entries) {
            Ok(()) => *previous = Some(entries),
            Err(error) => eprintln!("Could not publish Jump List: {error}"),
        }
    }
}

fn entries(recents: &[Recent]) -> Vec<Entry> {
    let paths: Vec<_> = recents
        .iter()
        .map(|recent| match &recent.target {
            Target::Local { path } => {
                if let Some(path) = path.strip_prefix(r"\\?\UNC\") {
                    Cow::Owned(format!(r"\\{path}"))
                } else {
                    Cow::Borrowed(path.strip_prefix(r"\\?\").unwrap_or(path))
                }
            }
            Target::Remote { path, .. } => Cow::Borrowed(path.as_str()),
        })
        .collect();
    let parents: Vec<Vec<_>> = recents
        .iter()
        .zip(&paths)
        .map(|(recent, path)| {
            let separator =
                |c| c == '/' || matches!(recent.target, Target::Local { .. }) && c == '\\';
            path.rsplit_once(separator)
                .map(|(parent, _)| parent.split(separator).collect())
                .unwrap_or_default()
        })
        .collect();

    let mut entries: Vec<_> = recents
        .iter()
        .enumerate()
        .map(|(index, recent)| {
            let parent = &parents[index];
            let peers: Vec<_> = recents
                .iter()
                .enumerate()
                .filter(|(other, candidate)| {
                    *other != index
                        && candidate.name == recent.name
                        && match (&recent.target, &candidate.target) {
                            (Target::Local { .. }, Target::Local { .. }) => true,
                            (Target::Remote { host, .. }, Target::Remote { host: other, .. }) => {
                                host == other
                            }
                            _ => false,
                        }
                })
                .map(|(other, _)| &parents[other])
                .collect();
            let path = if peers.is_empty() {
                None
            } else {
                let keep = 1 + peers
                    .iter()
                    .map(|other| {
                        parent
                            .iter()
                            .rev()
                            .zip(other.iter().rev())
                            .take_while(|(a, b)| a == b)
                            .count()
                    })
                    .max()
                    .unwrap_or_default();
                let split = parent.len().saturating_sub(keep);
                let path = if matches!(recent.target, Target::Local { .. }) {
                    // Preserve UNC roots when the server is needed to distinguish the paths.
                    let split = if split <= 2 && parent.starts_with(&["", ""]) {
                        0
                    } else {
                        split
                    };
                    parent[split..].join(r"\")
                } else {
                    parent[..split]
                        .iter()
                        .map(|part| {
                            let length = if part.starts_with('.') { 2 } else { 1 };
                            part.char_indices()
                                .nth(length)
                                .map_or(*part, |(index, _)| &part[..index])
                        })
                        .chain(parent[split..].iter().copied())
                        .collect::<Vec<_>>()
                        .join("/")
                };
                Some(path)
            };
            let name = &recent.name;
            let title = match (&recent.target, path) {
                (Target::Local { .. }, None) => name.clone(),
                (Target::Local { .. }, Some(path)) => format!("{name} ({path})"),
                (Target::Remote { host, .. }, None) => format!("{name} [{host}]"),
                (Target::Remote { host, .. }, Some(path)) => format!("{name} [{host}:{path}]"),
            };
            Entry {
                arguments: format!("{} {}", crate::OPEN_RECENT, recent.id),
                title,
                // Icon group order in the executable is defined in build.rs.
                icon: match DocumentFormat::from_name(name) {
                    DocumentFormat::Pdf => 1,
                    DocumentFormat::Markdown => 2,
                    DocumentFormat::Png
                    | DocumentFormat::Jpeg
                    | DocumentFormat::Webp
                    | DocumentFormat::Svg
                    | DocumentFormat::Mermaid => 3,
                },
            }
        })
        .collect();
    let mut seen = HashSet::new();
    let collisions: HashSet<_> = entries
        .iter()
        .filter_map(|entry| (!seen.insert(entry.title.clone())).then_some(entry.title.clone()))
        .collect();
    for ((entry, recent), path) in entries.iter_mut().zip(recents).zip(paths) {
        if collisions.contains(&entry.title) {
            entry.title = match &recent.target {
                Target::Local { .. } => format!("{} ({path})", recent.name),
                Target::Remote {
                    host, user, port, ..
                } => {
                    let user = user
                        .as_deref()
                        .map_or(String::new(), |user| format!("{user}@"));
                    let port = port.map_or(String::new(), |port| format!(":{port}"));
                    format!("{} [{user}{host}{port}:{path}]", recent.name)
                }
            };
        }
    }
    entries
}

fn publish(entries: &[Entry]) -> Result<()> {
    let executable: Vec<_> = std::env::current_exe()?
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    // All Shell interfaces are created, used and released on this thread.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let result = (|| {
            let list: ICustomDestinationList =
                CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
            let mut slots = 0;
            let removed: IObjectArray = list.BeginList(&mut slots)?;
            let executable = PCWSTR(executable.as_ptr());
            let result = append(&list, &removed, slots, executable, entries)
                .and_then(|()| add_tasks(&list, executable))
                .and_then(|()| list.CommitList());
            if result.is_err() {
                let _ = list.AbortList();
            }
            result
        })();
        CoUninitialize();
        result
    }
}

fn shell_link(executable: PCWSTR, title: &str, arguments: &str, icon: i32) -> Result<IShellLinkW> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(executable)?;
        link.SetArguments(&HSTRING::from(arguments))?;
        link.SetIconLocation(executable, icon)?;
        let properties: IPropertyStore = link.cast()?;
        properties.SetValue(&PKEY_Title, &PROPVARIANT::from(title))?;
        properties.Commit()?;
        Ok(link)
    }
}

fn add_tasks(list: &ICustomDestinationList, executable: PCWSTR) -> Result<()> {
    unsafe {
        let links: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        links.AddObject(&shell_link(
            executable,
            "New window",
            crate::BLANK_WINDOW,
            0,
        )?)?;
        let items: IObjectArray = links.cast()?;
        list.AddUserTasks(&items)
    }
}

fn append(
    list: &ICustomDestinationList,
    removed: &IObjectArray,
    slots: u32,
    executable: PCWSTR,
    entries: &[Entry],
) -> Result<()> {
    unsafe {
        let mut excluded = HashSet::new();
        for index in 0..removed.GetCount()? {
            if let Ok(link) = removed.GetAt::<IShellLinkW>(index) {
                let mut arguments = [0u16; 256];
                link.GetArguments(&mut arguments)?;
                let length = arguments
                    .iter()
                    .position(|&unit| unit == 0)
                    .unwrap_or(arguments.len());
                excluded.insert(String::from_utf16_lossy(&arguments[..length]));
            }
        }

        let links: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        for entry in entries
            .iter()
            .filter(|entry| !excluded.contains(&entry.arguments))
            .take(MAX_ENTRIES.min(slots as usize))
        {
            links.AddObject(&shell_link(
                executable,
                &entry.title,
                &entry.arguments,
                entry.icon,
            )?)?;
        }
        let items: IObjectArray = links.cast()?;
        if items.GetCount()? > 0 {
            match list.AppendCategory(w!("Recent files"), &items) {
                // Windows can disable Recent files independently of Tasks.
                Err(error) if error.code() == E_ACCESSDENIED => {}
                result => result?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_keep_filenames_and_disambiguate_matching_remote_paths() {
        let mut recents = [
            ("first", "draft.pdf", "/workspace/paper/figures/draft.pdf"),
            ("second", "draft.pdf", "/workspace/poster/figures/draft.pdf"),
            ("third", "notes.pdf", "/workspace/paper/notes.pdf"),
        ]
        .map(|(id, name, path)| Recent {
            id: id.into(),
            name: name.into(),
            target: Target::Remote {
                host: "lab-server".into(),
                path: path.into(),
                user: None,
                port: None,
            },
            opened: 0,
            view: Default::default(),
            asset_root: None,
        })
        .to_vec();
        recents.push(Recent {
            id: "local".into(),
            target: Target::Local {
                path: r"C:\papers\notes.pdf".into(),
            },
            ..recents[2].clone()
        });

        let entries = entries(&recents);
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.title.as_str())
                .collect::<Vec<_>>(),
            [
                "draft.pdf [lab-server:/w/paper/figures]",
                "draft.pdf [lab-server:/w/poster/figures]",
                "notes.pdf [lab-server]",
                "notes.pdf",
            ]
        );
        assert_eq!(entries[0].arguments, "--open-recent first");
    }

    #[test]
    fn local_labels_have_no_origin_suffix_and_icons_follow_file_type() {
        let recents = [
            ("notes.MARKDOWN", r"\\?\C:\work\notes.MARKDOWN"),
            ("plot.PNG", r"\\?\C:\work\paper\figures\plot.PNG"),
            ("plot.PNG", r"\\?\C:\work\poster\figures\plot.PNG"),
            ("image.jpeg", r"C:\work\image.jpeg"),
            ("photo.webp", r"C:\work\photo.webp"),
            ("chart.svg", r"C:\work\chart.svg"),
            ("flow.mmd", r"C:\work\flow.mmd"),
            ("report.pdf", r"C:\work\report.pdf"),
            ("report.pdf", r"D:\work\report.pdf"),
            ("plan.md", r"\\?\UNC\first\share\plan.md"),
            ("plan.md", r"\\?\UNC\second\share\plan.md"),
        ]
        .map(|(name, path)| Recent {
            id: path.into(),
            name: name.into(),
            target: Target::Local { path: path.into() },
            opened: 0,
            view: Default::default(),
            asset_root: None,
        });

        assert_eq!(
            entries(&recents)
                .iter()
                .map(|entry| (entry.title.as_str(), entry.icon))
                .collect::<Vec<_>>(),
            [
                ("notes.MARKDOWN", 2),
                (r"plot.PNG (paper\figures)", 3),
                (r"plot.PNG (poster\figures)", 3),
                ("image.jpeg", 3),
                ("photo.webp", 3),
                ("chart.svg", 3),
                ("flow.mmd", 3),
                (r"report.pdf (C:\work)", 1),
                (r"report.pdf (D:\work)", 1),
                (r"plan.md (\\first\share)", 2),
                (r"plan.md (\\second\share)", 2),
            ]
        );
    }
}
