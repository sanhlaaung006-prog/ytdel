// ytdel files — the library is just a folder on disk. That is what makes the
// app work offline: nothing to sync, nothing to query, nothing to expire.
use std::path::PathBuf;

pub fn root() -> PathBuf {
    if let Ok(p) = std::env::var("YTDEL_DIR") {
        return PathBuf::from(p);
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join("ytdel")
}

pub fn ensure() {
    let r = root();
    let _ = std::fs::create_dir_all(&r);
    let _ = std::fs::create_dir_all(r.join(".meta"));
}

pub fn kind_of(path: &str) -> &'static str {
    let e = path.rsplit('.').next().unwrap_or("").to_lowercase();
    match e.as_str() {
        "mp4" | "mkv" | "webm" | "mov" | "m4v" | "ts" => "video",
        "mp3" | "m4a" | "opus" | "flac" | "wav" | "aac" | "ogg" => "audio",
        "pdf" => "pdf",
        _ => "file",
    }
}

pub fn mime(path: &str) -> &'static str {
    let e = path.rsplit('.').next().unwrap_or("").to_lowercase();
    match e.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "opus" | "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "md" | "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[derive(Clone)]
pub struct FileItem {
    pub path: String,
    pub name: String,
    pub folder: String,
    pub kind: String,
    pub bytes: u64,
    pub modified: u64,
    pub has_notes: bool,
}

pub fn scan() -> Vec<FileItem> {
    ensure();
    let root = root();
    let mut out = Vec::new();
    let mut stack = vec![root.clone()];
    let mut guard = 0;
    while let Some(dir) = stack.pop() {
        guard += 1;
        if guard > 5000 {
            break;
        }
        let rd = match std::fs::read_dir(&dir) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for e in rd.flatten() {
            let p = e.path();
            let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            if name.starts_with('.') {
                continue;
            }
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            let media = ["mp4", "mkv", "webm", "mov", "m4v", "mp3", "m4a", "opus", "flac", "wav", "aac", "pdf"];
            if !media.contains(&ext.as_str()) {
                continue;
            }
            if ext == "part" {
                continue;
            }
            let meta = e.metadata().ok();
            let bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let modified = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let folder = p
                .parent()
                .and_then(|d| d.strip_prefix(&root).ok())
                .map(|d| d.to_string_lossy().to_string())
                .unwrap_or_default();
            let ps = p.to_string_lossy().to_string();
            out.push(FileItem {
                has_notes: notes_path(&ps).is_file(),
                kind: kind_of(&ps).to_string(),
                name,
                folder: if folder.is_empty() { "library".into() } else { folder },
                path: ps,
                bytes,
                modified,
            });
        }
    }
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out
}

pub fn inside_root(path: &str) -> bool {
    let r = root();
    let r = std::fs::canonicalize(&r).unwrap_or(r);
    match std::fs::canonicalize(path) {
        Ok(p) => p.starts_with(&r),
        Err(_) => false,
    }
}

pub fn notes_path(media: &str) -> PathBuf {
    PathBuf::from(format!("{}.md", media))
}

pub fn read_notes(media: &str) -> String {
    std::fs::read_to_string(notes_path(media)).unwrap_or_default()
}

pub fn append_notes(media: &str, text: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(notes_path(media))
    {
        let _ = writeln!(f, "{}", text);
    }
}

pub fn folders() -> Vec<(String, u32)> {
    let mut m: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();
    for f in scan() {
        *m.entry(f.folder).or_insert(0) += 1;
    }
    m.into_iter().collect()
}
