// ytdel net — all network through `curl`, which exists on Linux, macOS and Termux.
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> String {
    let s = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    s.to_string()
}

pub fn stamp() -> String {
    // YYYY-MM-DD HH:MM from epoch seconds (UTC) — small civil-date routine, no deps
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let days = secs / 86400;
    let rem = secs % 86400;
    let (mut y, mut d) = (1970i64, days);
    loop {
        let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
        let yd = if leap { 366 } else { 365 };
        if d >= yd {
            d -= yd;
            y += 1;
        } else {
            break;
        }
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let mdays = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut m = 0;
    while m < 12 && d >= mdays[m] {
        d -= mdays[m];
        m += 1;
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        y,
        m + 1,
        d + 1,
        rem / 3600,
        (rem % 3600) / 60
    )
}

pub fn slug(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in s.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
        if out.len() >= max {
            break;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "item".into()
    } else {
        out
    }
}

pub fn id_for(course: &str, title: &str) -> String {
    let mut h: u64 = 1469_597_934_665_603_155;
    for b in course.bytes().chain(b"|".iter().copied()).chain(title.bytes()) {
        h ^= b as u64;
        h = h.wrapping_mul(1_099_511_628_211);
    }
    format!("{}-{:06x}", slug(title, 28), (h & 0xff_ffff) as u32)
}

pub fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn human(b: u64) -> String {
    let f = b as f64;
    if f >= 1e9 {
        format!("{:.2} GB", f / 1e9)
    } else if f >= 1e6 {
        format!("{:.1} MB", f / 1e6)
    } else {
        format!("{:.0} KB", f / 1e3)
    }
}

pub fn have(bin: &str) -> bool {
    Command::new("sh")
        .arg("-c")
        .arg(format!("command -v {} >/dev/null 2>&1", bin))
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// GET body as string (returns "" on failure). 60s cap.
pub fn get(url: &str) -> String {
    let out = Command::new("curl")
        .args(["-fsSL", "--max-time", "60", "-A", "Mozilla/5.0 (ytdel)", url])
        .stdin(Stdio::null())
        .output();
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).to_string(),
        _ => String::new(),
    }
}

/// HEAD-ish size probe. Returns 0 when unknown.
pub fn size_of(url: &str) -> u64 {
    let out = Command::new("curl")
        .args(["-fsSIL", "--max-time", "30", "-A", "Mozilla/5.0 (ytdel)", url])
        .stdin(Stdio::null())
        .output();
    if let Ok(o) = out {
        let txt = String::from_utf8_lossy(&o.stdout).to_lowercase();
        let mut last = 0u64;
        for line in txt.lines() {
            if let Some(v) = line.strip_prefix("content-length:") {
                last = v.trim().parse().unwrap_or(last);
            }
        }
        return last;
    }
    0
}

/// Download to `dest` with resume + retries. Progress reported via callback on the
/// growing file size. Returns Ok(final_size).
pub fn download_with_progress<F: FnMut(u64)>(
    url: &str,
    dest: &str,
    progress: F,
) -> Result<u64, String> {
    let part = format!("{}.part", dest);
    let mut cb = progress;
    let mut last_err = String::new();
    for attempt in 1..=3 {
        let mut child = Command::new("curl")
            .args([
                "-fL",
                "--retry",
                "2",
                "--connect-timeout",
                "20",
                "--speed-time",
                "60",
                "--speed-limit",
                "1024",
                "-A",
                "Mozilla/5.0 (ytdel)",
                "-C",
                "-",
                "-o",
                &part,
                url,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start curl: {}", e))?;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(400));
            let sz = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
            cb(sz);
            match child.try_wait() {
                Ok(Some(st)) => {
                    if st.success() {
                        let sz = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
                        std::fs::rename(&part, dest).map_err(|e| e.to_string())?;
                        cb(sz);
                        return Ok(sz);
                    } else {
                        let mut e = String::new();
                        if let Some(mut se) = child.stderr.take() {
                            use std::io::Read;
                            let _ = se.read_to_string(&mut e);
                        }
                        last_err = e.lines().last().unwrap_or("curl failed").to_string();
                        break;
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    last_err = e.to_string();
                    break;
                }
            }
        }
        if attempt < 3 {
            std::thread::sleep(std::time::Duration::from_secs(2 * attempt as u64));
        }
    }
    Err(format!("download failed after 3 tries: {}", last_err))
}

pub fn sha256(path: &str) -> String {
    let out = Command::new("sha256sum").arg(path).output();
    if let Ok(o) = out {
        let s = String::from_utf8_lossy(&o.stdout).to_string();
        if let Some(h) = s.split_whitespace().next() {
            return h.to_string();
        }
    }
    String::new()
}

/// Free megabytes on the filesystem holding `path`.
pub fn free_mb(path: &str) -> u64 {
    let out = Command::new("df").args(["-Pm", path]).output();
    if let Ok(o) = out {
        let s = String::from_utf8_lossy(&o.stdout).to_string();
        if let Some(line) = s.lines().nth(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 4 {
                return cols[3].parse().unwrap_or(0);
            }
        }
    }
    0
}
