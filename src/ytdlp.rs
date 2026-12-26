// ytdel engine — wraps the open-source yt-dlp binary (the actual downloader for
// YouTube, TikTok, Facebook, X/Twitter, Reddit, Instagram, Vimeo, 1800+ sites).
use crate::json::{self, J};
use crate::net;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub fn engine() -> String {
    std::env::var("YTDEL_ENGINE").unwrap_or_else(|_| "yt-dlp".into())
}

pub fn engine_ok() -> Option<String> {
    Command::new(engine())
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn base_args() -> Vec<String> {
    let mut a: Vec<String> = vec!["--no-warnings".into(), "--no-mtime".into(), "--newline".into()];
    if net::have("node") {
        a.push("--js-runtimes".into());
        a.push("node".into());
    }
    let cookies = crate::files::root().join("cookies.txt");
    if cookies.is_file() {
        a.push("--cookies".into());
        a.push(cookies.to_string_lossy().to_string());
    }
    a
}

#[derive(Clone, Default)]
pub struct Fmt {
    pub id: String,
    pub ext: String,
    pub height: u32,
    pub fps: f64,
    pub vcodec: String,
    pub acodec: String,
    pub size: u64,
    pub tbr: f64,
}

#[derive(Clone, Default)]
pub struct Info {
    pub id: String,
    pub title: String,
    pub uploader: String,
    pub duration: f64,
    pub thumbnail: String,
    pub extractor: String,
    pub webpage_url: String,
    pub playlist_count: u32,
    pub formats: Vec<Fmt>,
    pub description: String,
}

/// Ask yt-dlp what this URL is. Blocks (call it from a worker thread).
pub fn probe(url: &str) -> Result<Info, String> {
    let mut args = base_args();
    args.extend([
        "-J".to_string(),
        "--no-playlist".to_string(),
        "--socket-timeout".to_string(),
        "20".to_string(),
        url.to_string(),
    ]);
    let mut child = Command::new(engine())
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run {} : {}", engine(), e))?;
    let deadline = Instant::now() + Duration::from_secs(150);
    let out = loop {
        match child.try_wait() {
            Ok(Some(_)) => break child.wait_with_output().map_err(|e| e.to_string())?,
            Ok(None) if Instant::now() > deadline => {
                let _ = child.kill();
                return Err("yt-dlp timed out (150s) — site is slow or blocking this IP".into());
            }
            _ => std::thread::sleep(Duration::from_millis(150)),
        }
    };
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err
            .lines()
            .find(|l| l.contains("ERROR"))
            .unwrap_or("yt-dlp could not read this link")
            .trim()
            .to_string();
        return Err(line.replace("ERROR: ", ""));
    }
    let txt = String::from_utf8_lossy(&out.stdout).to_string();
    let j = json::parse(&txt).ok_or("engine returned unreadable data")?;
    if matches!(j, J::Null) {
        return Err("this link is not a video the engine can read".into());
    }
    let formats: Vec<Fmt> = j
        .arr_of("formats")
        .iter()
        .map(|f| Fmt {
            id: f.opt_str("format_id"),
            ext: f.opt_str("ext"),
            height: f.opt_num("height") as u32,
            fps: f.opt_num("fps"),
            vcodec: f.opt_str("vcodec"),
            acodec: f.opt_str("acodec"),
            size: {
                let a = f.opt_num("filesize");
                if a > 0.0 { a as u64 } else { f.opt_num("filesize_approx") as u64 }
            },
            tbr: f.opt_num("tbr"),
        })
        .collect();
    Ok(Info {
        id: j.opt_str("id"),
        title: {
            let t = j.opt_str("title");
            if t.is_empty() { j.opt_str("fulltitle") } else { t }
        },
        uploader: {
            let u = j.opt_str("uploader");
            if u.is_empty() { j.opt_str("channel") } else { u }
        },
        duration: j.opt_num("duration"),
        thumbnail: j.opt_str("thumbnail"),
        extractor: j.opt_str("extractor_key"),
        webpage_url: j.opt_str("webpage_url"),
        playlist_count: j.opt_num("playlist_count") as u32,
        formats,
        description: j.opt_str("description"),
    })
}

/// Heights this video actually offers, best first.
pub fn heights(fmts: &[Fmt]) -> Vec<u32> {
    let mut h: Vec<u32> = fmts
        .iter()
        .filter(|f| f.height > 0 && f.vcodec != "none")
        .map(|f| f.height)
        .collect();
    h.sort_unstable_by(|a, b| b.cmp(a));
    h.dedup();
    h
}

pub fn has_audio_only(fmts: &[Fmt]) -> bool {
    fmts.iter().any(|f| f.vcodec == "none" && f.acodec != "none")
}

// ---------------------------------------------------------------- jobs
#[derive(Clone, Default)]
pub struct Job {
    pub id: String,
    pub url: String,
    pub title: String,
    pub folder: String,
    pub kind: String,
    pub status: String, // queued | running | done | error
    pub percent: f64,
    pub speed: String,
    pub eta: String,
    pub total: String,
    pub file: String,
    pub err: String,
    pub started: String,
}

pub type Jobs = Arc<Mutex<Vec<Job>>>;

pub fn new_jobs() -> Jobs {
    Arc::new(Mutex::new(Vec::new()))
}

fn set<F: FnOnce(&mut Job)>(jobs: &Jobs, id: &str, f: F) {
    let mut g = jobs.lock().unwrap();
    if let Some(j) = g.iter_mut().find(|x| x.id == id) {
        f(j);
    }
}

pub struct Start {
    pub url: String,
    pub title: String,
    pub folder: String,
    pub kind: String,
    pub height: u32,     // 0 = best
    pub container: String,
    pub subs: bool,
    pub playlist: bool,
}

fn human_rate(bps: f64) -> String {
    if bps >= 1e6 {
        format!("{:.1} MB/s", bps / 1e6)
    } else if bps > 0.0 {
        format!("{:.0} KB/s", bps / 1e3)
    } else {
        String::new()
    }
}

pub fn push_url(url: &str, title: &str, folder: &str, kind: &str, spec: &Start) -> String {
    format!("{}-{}-{}-{}", crate::net::slug(folder, 12), crate::net::slug(kind, 6), crate::net::slug(title, 18), crate::net::slug(url, 10))
        .chars()
        .take(64)
        .collect::<String>()
        .replace("--", "-")
        + &spec.height.to_string()
}

/// Start a download in the background. Returns the job id.
pub fn start(jobs: Jobs, spec: Start) -> String {
    let dir = crate::files::root().join(&spec.folder);
    let _ = std::fs::create_dir_all(&dir);
    let out_tpl = dir.join("%(title).120B.%(ext)s").to_string_lossy().to_string();
    let has_ff = net::have("ffmpeg");

    let mut args: Vec<String> = base_args();
    args.extend(["-o".into(), out_tpl.clone(), "--print".into(), "after_move:filepath".into()]);

    if spec.kind == "audio" {
        if has_ff {
            args.extend(["-x".into(), "--audio-format".into(), if spec.container == "m4a" { "m4a".into() } else { "mp3".into() }]);
        } else {
            args.extend(["-f".into(), "ba[ext=m4a]/ba[ext=webm]/ba".into()]);
        }
    } else {
        let h = spec.height;
        let lim = if h > 0 { format!("[height<={}]", h) } else { String::new() };
        if has_ff {
            args.extend([
                "-f".into(),
                format!("bv*{}+ba/b{}/bv*+ba/b", lim, lim),
                "--merge-output-format".into(),
                if spec.container == "webm" { "webm".into() } else { "mp4".into() },
            ]);
        } else {
            // no ffmpeg: pick a single progressive file so nothing needs merging
            args.extend(["-f".into(), format!("b{}/bv*{}+ba/b", lim, lim)]);
        }
    }
    if spec.subs && has_ff {
        args.extend(["--write-subs".into(), "--write-auto-subs".into(), "--sub-langs".into(), "en.*,my".into(), "--embed-subs".into()]);
    }
    if spec.playlist {
        args.push("--yes-playlist".into());
    } else {
        args.push("--no-playlist".into());
    }
    args.push(spec.url.clone());

    let id = format!("{}-{}", net::now(), jobs.lock().unwrap().len());
    {
        let mut g = jobs.lock().unwrap();
        g.insert(
            0,
            Job {
                id: id.clone(),
                url: spec.url.clone(),
                title: spec.title.clone(),
                folder: spec.folder.clone(),
                kind: spec.kind.clone(),
                status: "queued".into(),
                started: net::stamp(),
                ..Default::default()
            },
        );
        if g.len() > 60 {
            g.truncate(60);
        }
    }
    let id2 = id.clone();
    std::thread::spawn(move || {
        set(&jobs, &id2, |j| j.status = "running".into());
        let started = Instant::now();
        let mut child = match Command::new(engine())
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                let msg = format!("cannot start {}: {}", engine(), e);
                set(&jobs, &id2, |j| {
                    j.status = "error".into();
                    j.err = msg;
                });
                return;
            }
        };
        let mut found = String::new();
        if let Some(so) = child.stdout.take() {
            let r = BufReader::new(so);
            for line in r.lines().flatten() {
                let l = line.trim().to_string();
                if l.contains("[download]") && l.contains('%') {
                    // [download]  42.3% of  12.34MiB at  1.23MiB/s ETA 00:12
                    let pct = l
                        .split('%')
                        .next()
                        .and_then(|s| s.split_whitespace().last())
                        .and_then(|s| s.parse::<f64>().ok())
                        .unwrap_or(0.0);
                    let total = l
                        .split(" of ")
                        .nth(1)
                        .and_then(|s| s.split_whitespace().next())
                        .unwrap_or("")
                        .to_string();
                    let speed = l
                        .split(" at ")
                        .nth(1)
                        .and_then(|s| s.split_whitespace().next())
                        .unwrap_or("")
                        .to_string();
                    let eta = l
                        .split("ETA ")
                        .nth(1)
                        .and_then(|s| s.split_whitespace().next())
                        .unwrap_or("")
                        .to_string();
                    set(&jobs, &id2, |j| {
                        j.percent = pct;
                        if !total.is_empty() {
                            j.total = total;
                        }
                        j.speed = speed;
                        j.eta = eta;
                    });
                } else if l.starts_with('/') || (l.len() > 2 && l.as_bytes()[1] == b':') {
                    found = l;
                }
            }
        }
        let code = child.wait().map(|s| s.success()).unwrap_or(false);
        if !code {
            let mut e = String::new();
            if let Some(mut se) = child.stderr.take() {
                use std::io::Read;
                let _ = se.read_to_string(&mut e);
            }
            let msg = e
                .lines()
                .find(|l| l.contains("ERROR"))
                .unwrap_or("download failed")
                .replace("ERROR: ", "")
                .trim()
                .to_string();
            set(&jobs, &id2, |j| {
                j.status = "error".into();
                j.err = msg;
            });
            return;
        }
        if found.is_empty() || !std::path::Path::new(&found).exists() {
            found = newest_media(&dir, started).unwrap_or_default();
        }
        let sz = std::fs::metadata(&found).map(|m| m.len()).unwrap_or(0);
        let _ = sz;
        set(&jobs, &id2, |j| {
            j.status = "done".into();
            j.percent = 100.0;
            j.file = found.clone();
            j.speed = String::new();
            j.eta = String::new();
            j.total = crate::net::human(sz_of(&found));
        });
    });
    id
}

fn sz_of(p: &str) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

pub fn newest_media(dir: &std::path::Path, since: Instant) -> Option<String> {
    let exts = ["mp4", "mkv", "webm", "mov", "mp3", "m4a", "opus", "flac", "wav", "pdf"];
    let mut best: Option<(u64, String, u64)> = None;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !exts.contains(&ext.as_str()) {
                continue;
            }
            let meta = match e.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let age_ok = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs().saturating_sub(modified) < 60 * 60 * 6)
                .unwrap_or(true);
            if !age_ok && since.elapsed().as_secs() < 2 {
                continue;
            }
            let cand = (meta.len(), p.to_string_lossy().to_string(), modified);
            if best.as_ref().map(|b| cand.2 >= b.2).unwrap_or(true) {
                best = Some(cand);
            }
        }
    }
    best.map(|b| b.1)
}

pub fn _unused_rate(bps: f64) -> String {
    human_rate(bps)
}
