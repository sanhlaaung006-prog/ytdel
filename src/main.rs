// ytdel — paste a link, pick your settings, get the file. Offline library after.
// Engine: yt-dlp (open source, 1800+ sites). Server/UI: this binary.
mod files;
mod json;
mod net;
mod server;
mod ytdlp;

use std::time::Duration;

const V: &str = "0.2.0";

fn arg(args: &[String], k: &str) -> Option<String> {
    args.iter().position(|a| a == k).and_then(|i| args.get(i + 1).cloned())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("serve");
    files::ensure();
    match cmd {
        "serve" | "web" | "app" => {
            let port = arg(&args, "--port").and_then(|v| v.parse().ok()).unwrap_or(8789u16);
            let host = arg(&args, "--host").unwrap_or_else(|| "0.0.0.0".into());
            server::serve(ytdlp::new_jobs(), &host, port);
        }
        "doctor" => {
            println!("ytdel {} — doctor", V);
            match ytdlp::engine_ok() {
                Some(v) => println!("  engine yt-dlp : {}", v),
                None => println!("  engine yt-dlp : MISSING  →  pip install -U yt-dlp"),
            }
            println!("  ffmpeg        : {}", if net::have("ffmpeg") { "yes (merging + mp3)" } else { "no (single-file formats only)" });
            println!("  node          : {}", if net::have("node") { "yes (better YouTube support)" } else { "no" });
            println!("  library       : {}", files::root().display());
            println!("  files         : {}", files::scan().len());
            println!("  free disk     : {} MB", net::free_mb(&files::root().to_string_lossy()));
            println!("  cookies       : {}", if files::root().join("cookies.txt").is_file() { "present" } else { "none" });
        }
        "ls" => {
            let items = files::scan();
            for f in &items {
                println!("{:<6} {:>9}  {:<20} {}", f.kind, net::human(f.bytes), f.folder, f.name);
            }
            println!("\n{} file(s) in {}", items.len(), files::root().display());
        }
        "probe" => match args.get(1) {
            Some(u) => match ytdlp::probe(u) {
                Ok(i) => {
                    println!("title     : {}", i.title);
                    println!("uploader  : {}", i.uploader);
                    println!("extractor : {}", i.extractor);
                    println!("duration  : {:.0}s", i.duration);
                    println!("heights   : {:?}", ytdlp::heights(&i.formats));
                    println!("audio only: {}", ytdlp::has_audio_only(&i.formats));
                }
                Err(e) => println!("failed: {}", e),
            },
            None => println!("usage: ytdel probe <url>"),
        },
        "get" => {
            let url = match args.get(1) {
                Some(u) => u.clone(),
                None => {
                    eprintln!("usage: ytdel get <url> [--audio] [--height 720] [--folder name]");
                    return;
                }
            };
            let info = match ytdlp::probe(&url) {
                Ok(i) => i,
                Err(e) => {
                    eprintln!("cannot read link: {}", e);
                    return;
                }
            };
            let kind = if args.iter().any(|a| a == "--audio") { "audio" } else { "video" };
            println!("{}  [{}]", info.title, info.extractor);
            let jobs = ytdlp::new_jobs();
            let id = ytdlp::start(
                jobs.clone(),
                ytdlp::Start {
                    url,
                    title: info.title.clone(),
                    folder: arg(&args, "--folder").unwrap_or_else(|| "Downloads".into()),
                    kind: kind.into(),
                    height: arg(&args, "--height").and_then(|v| v.parse().ok()).unwrap_or(0),
                    container: arg(&args, "--container").unwrap_or_else(|| "mp4".into()),
                    subs: args.iter().any(|a| a == "--subs"),
                    playlist: args.iter().any(|a| a == "--playlist"),
                },
            );
            loop {
                std::thread::sleep(Duration::from_millis(700));
                let g = jobs.lock().unwrap();
                if let Some(j) = g.iter().find(|x| x.id == id) {
                    print!("\r  {:>5.1}%  {:<10} {:<10}", j.percent, j.speed, j.eta);
                    use std::io::Write;
                    let _ = std::io::stdout().flush();
                    if j.status == "done" || j.status == "error" {
                        println!();
                        if j.status == "done" {
                            println!("saved: {}", j.file);
                        } else {
                            println!("failed: {}", j.err);
                        }
                        break;
                    }
                }
            }
        }
        "help" | "-h" | "--help" => {
            println!(
                r#"ytdel {v}

  ytdel                     start the web app (http://127.0.0.1:8789)
  ytdel serve --port 8789   same, explicit
  ytdel doctor              check engine + disk
  ytdel probe <url>         what is behind this link?
  ytdel get <url> [--audio] [--height 720] [--folder Lectures] [--subs]
  ytdel ls                  list the offline library

library folder: {lib}
engine        : yt-dlp (open source)
"#,
                v = V,
                lib = files::root().display()
            )
        }
        "version" | "-V" => println!("ytdel {}", V),
        other => {
            eprintln!("unknown command '{}' — try: ytdel help", other);
            std::process::exit(2);
        }
    }
}
