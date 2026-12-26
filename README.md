# ytdel

**Paste a link → pick your settings → download.** Then it all works offline.

A small, clean web app for saving videos, audio and lectures from **YouTube, TikTok,
Facebook, X/Twitter, Reddit, Instagram, Vimeo and 1800+ other sites**, with a library
that lives on your own device.

- 🎯 **Engine:** [yt-dlp](https://github.com/yt-dlp/yt-dlp) (the open-source downloader, installed as-is — no re-invention)
- 🖥 **App:** one Rust binary, zero dependencies, serves the UI itself
- ✈️ **Offline:** everything you download is a normal file in a normal folder. The app,
  the player and your notes keep working with no network at all.
- 📱 **Runs on a phone** (Termux), a laptop, or a server. No account, no cloud, no telemetry.

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/sanhlaaung006-prog/ytdel/main/install.sh | bash
```

That installs `yt-dlp` + `ffmpeg` if missing, builds the binary, and prints the URL.

Manual, if you prefer:

```bash
pip install -U yt-dlp          # the engine
cargo build --release          # the app
./target/release/ytdel         # http://127.0.0.1:8789
```

## Use

1. Paste a link.
2. **Fetch** — it shows the thumbnail, title, channel, duration and every quality
   the site actually offers (with file sizes).
3. Choose **Video** or **Audio only**, quality, container (MP4/MKV/WEBM/MP3/M4A),
   subtitles on/off, and the folder name.
4. **Download.** Progress is live; you can close the tab — the server keeps going.
5. Open **Library** to play, download or delete. Add notes next to any file.

### Command line

```bash
ytdel                       # start the web app
ytdel probe <url>           # what's behind this link?
ytdel get <url> --height 720 --folder Lectures
ytdel get <url> --audio
ytdel ls                    # offline library
ytdel doctor                # engine / ffmpeg / disk
```

## Where things live

```
~/ytdel/<folder>/<title>.mp4     downloads (normal files — any player opens them)
~/ytdel/<title>.mp4.md           notes for that file
~/ytdel/cookies.txt              optional, for sites that need a login
```

## Why it works offline

There is no database and no upload step: the library *is* the folder. The server
just lists files and streams them with HTTP Range support, so seeking works even
on a phone with no internet. Notes are sidecar `.md` files.

## Sites that need cookies

YouTube on a shared/datacenter IP may ask "confirm you're not a bot", and private
posts on any site need a session. Export `cookies.txt` from your browser
(any "Get cookies.txt" extension) and paste it in **Settings**. It stays on the
device and is only passed to yt-dlp.

## Requirements

| thing | why | needed |
|---|---|---|
| `yt-dlp` | the download engine | **yes** |
| `curl` | nothing — the app uses it for nothing critical | no |
| `ffmpeg` | merging 1080p+ video+audio, mp3 conversion, subtitles | recommended |
| `node` | better YouTube signature handling | recommended |

Without `ffmpeg` ytdel still works — it picks a single-file format instead of
merging separate video/audio streams.

## License

MIT. yt-dlp is Unlicense; ffmpeg is LGPL/GPL. Download only what you have the
right to download.
