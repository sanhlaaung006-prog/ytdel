// ytdel server — clean web app over the yt-dlp engine + a folder of files.
use crate::files;
use crate::json::esc;
use crate::net;
use crate::ytdlp::{self, Start};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

const UI: &str = include_str!("../web/index.html");

fn form(s: &str) -> Vec<(String, String)> {
    let mut v = Vec::new();
    for pair in s.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, val) = pair.split_once('=').unwrap_or((pair, ""));
        let dec = |x: &str| net::pct_decode(&x.replace('+', " "));
        v.push((dec(k), dec(val)));
    }
    v
}

fn qs(p: &str) -> Vec<(String, String)> {
    match p.split_once('?') {
        Some((_, q)) => form(q),
        None => Vec::new(),
    }
}

fn field<'a>(v: &'a [(String, String)], k: &str) -> String {
    v.iter().find(|(kk, _)| kk == k).map(|(_, vv)| vv.clone()).unwrap_or_default()
}

fn respond(s: &mut TcpStream, code: &str, ct: &str, body: &[u8]) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n",
        code,
        ct,
        body.len()
    );
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
    Ok(())
}

fn json(s: &mut TcpStream, body: String) -> std::io::Result<()> {
    respond(s, "200 OK", "application/json; charset=utf-8", body.as_bytes());
    Ok(())
}

fn info_json(i: &ytdlp::Info) -> String {
    let heights: Vec<String> = ytdlp::heights(&i.formats).iter().map(|h| h.to_string()).collect();
    let mut best_for: Vec<(u32, u64)> = Vec::new();
    for f in &i.formats {
        if f.height == 0 || f.size == 0 || f.vcodec == "none" {
            continue;
        }
        match best_for.iter_mut().find(|(h, _)| *h == f.height) {
            Some(slot) => {
                if f.size > slot.1 {
                    slot.1 = f.size
                }
            }
            None => best_for.push((f.height, f.size)),
        }
    }
    let sizes: Vec<String> = best_for
        .iter()
        .map(|(h, s)| format!("{{\"h\":{},\"size\":\"{}\"}}", h, net::human(*s)))
        .collect();
    format!(
        "{{\"ok\":true,\"id\":\"{}\",\"title\":\"{}\",\"uploader\":\"{}\",\"duration\":{},\"thumbnail\":\"{}\",\"extractor\":\"{}\",\"url\":\"{}\",\"heights\":[{}],\"sizes\":[{}],\"audio\":{},\"has_ffmpeg\":{}}}",
        esc(&i.id),
        esc(&i.title),
        esc(&i.uploader),
        i.duration.ceil(),
        esc(&i.thumbnail),
        esc(&i.extractor),
        esc(if i.webpage_url.is_empty() { "" } else { &i.webpage_url }),
        heights.join(","),
        sizes.join(","),
        ytdlp::has_audio_only(&i.formats),
        net::have("ffmpeg")
    )
}

fn library_json() -> String {
    let items = files::scan();
    let mut out = String::from("{\"ok\":true,\"root\":\"");
    out.push_str(&esc(&files::root().to_string_lossy()));
    out.push_str("\",\"items\":[");
    for (n, f) in items.iter().enumerate() {
        if n > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"path\":\"{}\",\"name\":\"{}\",\"folder\":\"{}\",\"kind\":\"{}\",\"bytes\":{},\"size\":\"{}\",\"modified\":{},\"notes\":{}}}",
            esc(&f.path),
            esc(&f.name),
            esc(&f.folder),
            esc(&f.kind),
            f.bytes,
            net::human(f.bytes),
            f.modified,
            f.has_notes
        ));
    }
    out.push_str("],\"folders\":[");
    for (n, (name, count)) in files::folders().iter().enumerate() {
        if n > 0 {
            out.push(',');
        }
        out.push_str(&format!("{{\"name\":\"{}\",\"count\":{}}}", esc(name), count));
    }
    out.push_str("]}");
    out
}

fn jobs_json(jobs: &ytdlp::Jobs) -> String {
    let g = jobs.lock().unwrap();
    let mut out = String::from("{\"ok\":true,\"jobs\":[");
    for (n, j) in g.iter().enumerate() {
        if n > 0 {
            out.push(',');
        }
        out.push_str(&format!(
            "{{\"id\":\"{}\",\"title\":\"{}\",\"folder\":\"{}\",\"kind\":\"{}\",\"status\":\"{}\",\"percent\":{:.1},\"speed\":\"{}\",\"eta\":\"{}\",\"total\":\"{}\",\"file\":\"{}\",\"err\":\"{}\"}}",
            esc(&j.id), esc(&j.title), esc(&j.folder), esc(&j.kind), esc(&j.status),
            j.percent, esc(&j.speed), esc(&j.eta), esc(&j.total), esc(&j.file), esc(&j.err)
        ));
    }
    out.push_str("]}");
    out
}

fn stream_file(path: &str, range: Option<String>, s: &mut TcpStream) -> std::io::Result<()> {
    if !files::inside_root(path) {
        return respond(s, "403 Forbidden", "text/plain", b"outside the library\n");
    }
    let mut f = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return respond(s, "404 Not Found", "text/plain", b"missing\n"),
    };
    let size = f.metadata().map(|m| m.len()).unwrap_or(0);
    let (mut start, mut end, mut partial) = (0u64, size.saturating_sub(1), false);
    if let Some(r) = range {
        if let Some(spec) = r.strip_prefix("bytes=") {
            let parts: Vec<&str> = spec.split('-').collect();
            if parts.len() == 2 {
                if let Ok(v) = parts[0].trim().parse::<u64>() {
                    start = v;
                }
                if let Ok(v) = parts[1].trim().parse::<u64>() {
                    if v > 0 && v < size {
                        end = v;
                    }
                }
                partial = true;
            }
        }
    }
    let len = end.saturating_sub(start) + 1;
    let head = if partial {
        format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Type: {}\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
            files::mime(path), start, end, size, len
        )
    } else {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
            files::mime(path), len
        )
    };
    if s.write_all(head.as_bytes()).is_err() {
        return Ok(());
    }
    if f.seek(SeekFrom::Start(start)).is_err() {
        return Ok(());
    }
    let mut left = len;
    let mut buf = vec![0u8; 128 * 1024];
    while left > 0 {
        let want = std::cmp::min(buf.len() as u64, left) as usize;
        match f.read(&mut buf[..want]) {
            Ok(0) => break,
            Ok(n) => {
                if s.write_all(&buf[..n]).is_err() {
                    break;
                }
                left -= n as u64;
            }
            Err(_) => break,
        }
    }
    Ok(())
}

pub fn serve(jobs: ytdlp::Jobs, host: &str, port: u16) {
    files::ensure();
    let listener = match TcpListener::bind((host, port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("cannot bind {}:{} — {}", host, port, e);
            std::process::exit(1);
        }
    };
    println!("\n  ytdel  ·  open http://127.0.0.1:{}", port);
    println!("  library: {}", files::root().display());
    match ytdlp::engine_ok() {
        Some(v) => println!("  engine : yt-dlp {}", v),
        None => println!("  engine : MISSING — install with: pip install -U yt-dlp"),
    }
    println!("  ffmpeg : {}\n", if net::have("ffmpeg") { "yes (merge + mp3)" } else { "no (single-file formats only)" });
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let jobs = jobs.clone();
        std::thread::spawn(move || {
            let _ = handle(stream, jobs, Arc::new(()));
        });
    }
}

fn handle(mut s: TcpStream, jobs: ytdlp::Jobs, _k: Arc<()>) -> std::io::Result<()> {
    s.set_read_timeout(Some(std::time::Duration::from_secs(60)))?;
    s.set_write_timeout(Some(std::time::Duration::from_secs(600)))?;
    let mut r = BufReader::new(s.try_clone()?);
    let mut line = String::new();
    if r.read_line(&mut line)? == 0 {
        return Ok(());
    }
    let mut it = line.split_whitespace();
    let method = it.next().unwrap_or("").to_string();
    let path = it.next().unwrap_or("/").to_string();
    let mut clen = 0usize;
    let mut range = None;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 {
            break;
        }
        let t = h.trim_end();
        if t.is_empty() {
            break;
        }
        let low = t.to_lowercase();
        if let Some(v) = low.strip_prefix("content-length:") {
            clen = v.trim().parse().unwrap_or(0);
        }
        if low.starts_with("range:") {
            range = Some(t[t.find(':').map(|i| i + 1).unwrap_or(0)..].trim().to_string());
        }
    }
    let mut body = vec![0u8; clen];
    if clen > 0 {
        let _ = r.read_exact(&mut body);
    }
    let bs = String::from_utf8_lossy(&body).to_string();
    let route = path.split('?').next().unwrap_or("/").to_string();
    let q = qs(&path);

    match (method.as_str(), route.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => respond(&mut s, "200 OK", "text/html; charset=utf-8", UI.as_bytes()),
        ("GET", "/favicon.ico") => respond(&mut s, "204 No Content", "image/x-icon", b""),
        ("GET", "/api/engine") => {
            let v = ytdlp::engine_ok().unwrap_or_default();
            json(
                &mut s,
                format!(
                    "{{\"ok\":true,\"engine\":\"{}\",\"ffmpeg\":{},\"node\":{},\"root\":\"{}\",\"free_mb\":{}}}",
                    esc(&v),
                    net::have("ffmpeg"),
                    net::have("node"),
                    esc(&files::root().to_string_lossy()),
                    net::free_mb(&files::root().to_string_lossy())
                ),
            )
        }
        ("POST", "/api/probe") => {
            let f = form(&bs);
            let url = field(&f, "url");
            if !url.starts_with("http") {
                return json(&mut s, "{\"ok\":false,\"error\":\"paste a full link (https://...)\"}".into());
            }
            match ytdlp::probe(&url) {
                Ok(info) => json(&mut s, info_json(&info)),
                Err(e) => json(&mut s, format!("{{\"ok\":false,\"error\":\"{}\"}}", esc(&e))),
            }
        }
        ("POST", "/api/start") => {
            let f = form(&bs);
            let url = field(&f, "url");
            if !url.starts_with("http") {
                return json(&mut s, "{\"ok\":false,\"error\":\"missing url\"}".into());
            }
            let folder = {
                let f = field(&f, "folder");
                let f: String = f.chars().map(|c| if c.is_alphanumeric() || " -_.".contains(c) { c } else { '-' }).collect();
                if f.trim().is_empty() { "Downloads".to_string() } else { f.trim().to_string() }
            };
            let spec = Start {
                url,
                title: field(&f, "title"),
                folder,
                kind: {
                    let k = field(&f, "kind");
                    if k == "audio" { "audio".to_string() } else { "video".to_string() }
                },
                height: field(&f, "height").parse().unwrap_or(0),
                container: {
                    let c = field(&f, "container");
                    if c.is_empty() { "mp4".to_string() } else { c }
                },
                subs: field(&f, "subs") == "1",
                playlist: field(&f, "playlist") == "1",
            };
            let id = ytdlp::start(jobs.clone(), spec);
            json(&mut s, format!("{{\"ok\":true,\"job\":\"{}\"}}", esc(&id)))
        }
        ("GET", "/api/jobs") => json(&mut s, jobs_json(&jobs)),
        ("GET", "/api/library") => json(&mut s, library_json()),
        ("GET", "/api/notes") => {
            let p = field(&q, "f");
            if !files::inside_root(&p) {
                return json(&mut s, "{\"ok\":false,\"error\":\"outside library\"}".into());
            }
            json(&mut s, format!("{{\"ok\":true,\"notes\":\"{}\"}}", esc(&files::read_notes(&p))))
        }
        ("POST", "/api/notes") => {
            let f = form(&bs);
            let p = field(&f, "f");
            let text = field(&f, "text");
            if !files::inside_root(&p) {
                return json(&mut s, "{\"ok\":false,\"error\":\"outside library\"}".into());
            }
            if !text.trim().is_empty() {
                files::append_notes(&p, &format!("- {} {}", net::stamp(), text.trim()));
            }
            json(&mut s, "{\"ok\":true}".into())
        }
        ("POST", "/api/delete") => {
            let f = form(&bs);
            let p = field(&f, "f");
            if !files::inside_root(&p) {
                return json(&mut s, "{\"ok\":false,\"error\":\"outside library\"}".into());
            }
            let _ = std::fs::remove_file(&p);
            let _ = std::fs::remove_file(files::notes_path(&p));
            json(&mut s, "{\"ok\":true}".into())
        }
        ("POST", "/api/cookies") => {
            let f = form(&bs);
            let txt = field(&f, "text");
            let p = files::root().join("cookies.txt");
            if txt.trim().is_empty() {
                let _ = std::fs::remove_file(&p);
                return json(&mut s, "{\"ok\":true,\"removed\":true}".into());
            }
            let _ = std::fs::write(&p, txt);
            json(&mut s, "{\"ok\":true}".into())
        }
        ("GET", p) if p == "/media" || p == "/file" => {
            let path = field(&q, "f");
            stream_file(&path, range, &mut s)
        }
        _ => respond(&mut s, "404 Not Found", "text/plain", b"not found\n"),
    };
    Ok(())
}
