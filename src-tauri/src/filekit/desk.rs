//! The user's everyday folders for «Полка»: how many files each one holds,
//! when it last changed, a few pictures for its cover, and the newest
//! pictures of all of them. Reads names, dates and nothing else; the island
//! asks for the pictures themselves one by one (`hub_shelf_thumbnail`).

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// A folder with more entries than this is counted up to here («10000+»).
const MAX_ENTRIES: usize = 10_000;
const COVERS: usize = 3;
const RECENT: usize = 18;
const PICTURES: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif"];

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeskFolder {
    pub id: &'static str,
    pub path: String,
    /// None where nobody has looked inside.
    pub count: Option<usize>,
    /// There are more than `count`.
    pub more: bool,
    /// Unix milliseconds of the newest file.
    pub changed: Option<u64>,
    /// The newest pictures, for the cover.
    pub covers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecentPicture {
    pub path: String,
    pub name: String,
    pub changed: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Desk {
    pub folders: Vec<DeskFolder>,
    pub recent: Vec<RecentPicture>,
}

struct Listed {
    path: PathBuf,
    name: String,
    changed: u64,
    picture: bool,
}

fn millis(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// What Windows and macOS keep in a folder for themselves, and hidden files.
fn service(name: &str) -> bool {
    name.starts_with('.') || name.starts_with("~$") || name.eq_ignore_ascii_case("desktop.ini")
}

fn list(dir: &Path) -> (Vec<Listed>, bool) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (Vec::new(), false);
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if service(&name) {
            continue;
        }
        if out.len() == MAX_ENTRIES {
            return (out, true);
        }
        let Ok(meta) = entry.metadata() else { continue };
        let path = entry.path();
        let picture = meta.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| PICTURES.contains(&e.to_lowercase().as_str()));
        out.push(Listed {
            changed: meta.modified().map(millis).unwrap_or(0),
            path,
            name,
            picture,
        });
    }
    (out, false)
}

/// Looks through `places` (an id and its folder); missing folders are left out.
pub fn look(places: &[(&'static str, PathBuf)]) -> Desk {
    let mut folders = Vec::new();
    let mut recent: Vec<RecentPicture> = Vec::new();
    for (id, dir) in places {
        if !dir.is_dir() {
            continue;
        }
        let (files, more) = list(dir);
        let mut pictures: Vec<&Listed> = files.iter().filter(|f| f.picture).collect();
        pictures.sort_by_key(|f| std::cmp::Reverse(f.changed));
        folders.push(DeskFolder {
            id,
            path: dir.to_string_lossy().into_owned(),
            count: Some(files.len()),
            more,
            changed: files.iter().map(|f| f.changed).max().filter(|t| *t > 0),
            covers: pictures
                .iter()
                .take(COVERS)
                .map(|f| f.path.to_string_lossy().into_owned())
                .collect(),
        });
        recent.extend(pictures.iter().take(RECENT).map(|f| RecentPicture {
            path: f.path.to_string_lossy().into_owned(),
            name: f.name.clone(),
            changed: f.changed,
        }));
    }
    recent.sort_by_key(|f| std::cmp::Reverse(f.changed));
    recent.truncate(RECENT);
    Desk { folders, recent }
}

/// Screenshots, downloads, the desktop, documents: whatever of them exists.
pub fn desk() -> Desk {
    let places: Vec<(&'static str, PathBuf)> = ["screenshots", "downloads", "desktop", "documents"]
        .into_iter()
        .filter_map(|id| Some((id, crate::tools::files::folder_alias(id)?)))
        .collect();
    // macOS asks the user before a program reads these folders. Opening the
    // shelf is no reason for that question: the folders stand there unread.
    if cfg!(target_os = "macos") {
        return unread(&places);
    }
    look(&places)
}

fn unread(places: &[(&'static str, PathBuf)]) -> Desk {
    Desk {
        folders: places
            .iter()
            .map(|(id, dir)| DeskFolder {
                id,
                path: dir.to_string_lossy().into_owned(),
                count: None,
                more: false,
                changed: None,
                covers: Vec::new(),
            })
            .collect(),
        recent: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_files_and_picks_the_newest_pictures() {
        let dir = std::env::temp_dir().join(format!("jarvis-desk-{}", uuid::Uuid::new_v4()));
        let shots = dir.join("shots");
        std::fs::create_dir_all(&shots).unwrap();
        for (i, name) in ["a.png", "b.JPG", "c.txt", "d.webp", "e.png"]
            .iter()
            .enumerate()
        {
            let p = shots.join(name);
            std::fs::write(&p, b"x").unwrap();
            let at = UNIX_EPOCH + std::time::Duration::from_secs(1_000 + i as u64);
            std::fs::File::options()
                .write(true)
                .open(&p)
                .unwrap()
                .set_modified(at)
                .unwrap();
        }
        std::fs::write(shots.join("desktop.ini"), b"x").unwrap();
        std::fs::write(shots.join(".hidden.png"), b"x").unwrap();

        let desk = look(&[("screenshots", shots), ("downloads", dir.join("none"))]);
        assert_eq!(desk.folders.len(), 1);
        let f = &desk.folders[0];
        assert_eq!((f.id, f.count, f.more), ("screenshots", Some(5), false));
        assert_eq!(f.changed, Some(1_004_000));
        let names: Vec<&str> = desk.recent.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["e.png", "d.webp", "b.JPG", "a.png"]);
        assert_eq!(f.covers.len(), 3);
        assert!(f.covers[0].ends_with("e.png"));
        let closed = unread(&[("downloads", dir.clone())]);
        assert_eq!(closed.folders[0].count, None);
        assert!(closed.recent.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
