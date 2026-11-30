use crate::Service;
use oryc_core::{Recent, Target};
use std::{
    collections::HashSet, fs::OpenOptions, os::windows::ffi::OsStrExt, path::PathBuf, sync::Mutex,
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
}

pub struct State {
    previous: Mutex<Option<Vec<Entry>>>,
    lock_path: PathBuf,
}

impl State {
    pub fn new(lock_path: PathBuf) -> Self {
        Self {
            previous: Mutex::new(None),
            lock_path,
        }
    }
}

pub fn schedule(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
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
        let recents = handle.state::<Service>().recents();
        let entries = entries(&recents);
        let mut previous = state.previous.lock().unwrap();
        if previous.as_ref() != Some(&entries) {
            match publish(&entries) {
                Ok(()) => *previous = Some(entries),
                Err(error) => eprintln!("Could not publish Jump List: {error}"),
            }
        }
    });
}

fn entries(recents: &[Recent]) -> Vec<Entry> {
    let names: Vec<_> = recents
        .iter()
        .map(|recent| format!("{} [{}]", recent.name, recent.target.label()))
        .collect();
    let parents: Vec<Vec<_>> = recents
        .iter()
        .map(|recent| {
            let path = recent.target.path();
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
            let name = &names[index];
            let parent = &parents[index];
            let peers: Vec<_> = names
                .iter()
                .enumerate()
                .filter(|(other, candidate)| *other != index && *candidate == name)
                .map(|(other, _)| &parents[other])
                .collect();
            let mut title = name.clone();
            if !peers.is_empty() {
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
                let path = parent[..split]
                    .iter()
                    .map(|part| {
                        let length = if part.starts_with('.') { 2 } else { 1 };
                        part.char_indices()
                            .nth(length)
                            .map_or(*part, |(index, _)| &part[..index])
                    })
                    .chain(parent[split..].iter().copied())
                    .collect::<Vec<_>>()
                    .join("/");
                title = format!("{} [{}:{path}]", recent.name, recent.target.label());
            }
            Entry {
                arguments: format!("{} {}", crate::OPEN_RECENT, recent.id),
                title,
            }
        })
        .collect();
    let mut seen = HashSet::new();
    let collisions: HashSet<_> = entries
        .iter()
        .filter_map(|entry| (!seen.insert(entry.title.clone())).then_some(entry.title.clone()))
        .collect();
    for (entry, recent) in entries.iter_mut().zip(recents) {
        if collisions.contains(&entry.title) {
            let path = recent.target.path();
            entry.title = match &recent.target {
                Target::Local { .. } => format!("{} [Local:{path}]", recent.name),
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
        links.AddObject(&shell_link(executable, "New window", crate::NEW_WINDOW, 0)?)?;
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
            // The secondary icon embedded by build.rs is the folded-page document icon.
            links.AddObject(&shell_link(executable, &entry.title, &entry.arguments, 1)?)?;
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
        let recents = [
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
            ]
        );
        assert_eq!(entries[0].arguments, "--open-recent first");
    }
}
