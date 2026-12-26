#!/bin/bash
# ytdel installer — phone (Termux), Linux or macOS. One paste:
#
#   curl -fsSL https://raw.githubusercontent.com/sanhlaaung006-prog/ytdel/main/install.sh | bash
#
# Installs the engine (yt-dlp) + ffmpeg if missing, builds the binary, starts the
# web app in the background and prints the URL. Re-running updates in place.
set -u

REPO="https://github.com/sanhlaaung006-prog/ytdel.git"
SRC="${YTDEL_SRC:-$HOME/ytdel-src}"
PORT="${YTDEL_PORT:-8789}"
TERMUX=0
[ -n "${PREFIX:-}" ] && case "$PREFIX" in *com.termux*) TERMUX=1 ;; esac
[ -d /data/data/com.termux ] && TERMUX=1

say()  { printf "\n==> %s\n" "$*"; }
warn() { printf "    ! %s\n" "$*"; }
die()  { printf "\nERROR: %s\n" "$*" >&2; exit 1; }

# ---------------------------------------------------------------- packages
say "Checking tools"
if command -v pkg >/dev/null 2>&1 && [ "$TERMUX" = 1 ]; then
  pkg install -y python git rust ffmpeg >/dev/null 2>&1 || warn "some packages failed (continuing)"
elif command -v apt >/dev/null 2>&1; then
  command -v curl >/dev/null 2>&1 || apt-get install -y curl >/dev/null 2>&1 || true
elif command -v brew >/dev/null 2>&1; then
  command -v ffmpeg >/dev/null 2>&1 || brew install -q ffmpeg >/dev/null 2>&1 || true
fi

command -v curl >/dev/null 2>&1 || die "curl is required"
command -v cargo >/dev/null 2>&1 || die "cargo (Rust) is required — Termux: pkg install rust"

# engine
if ! command -v yt-dlp >/dev/null 2>&1; then
  say "Installing yt-dlp (engine)"
  python3 -m pip install -U yt-dlp >/dev/null 2>&1 || pip install -U yt-dlp >/dev/null 2>&1 || warn "pip failed — install yt-dlp yourself"
fi
YTDLP_V="$(yt-dlp --version 2>/dev/null || echo missing)"
echo "    yt-dlp: $YTDLP_V"
command -v ffmpeg >/dev/null 2>&1 && echo "    ffmpeg: $(ffmpeg -version 2>/dev/null | head -1 | cut -d' ' -f3)" || warn "no ffmpeg — single-file formats only"
command -v node   >/dev/null 2>&1 && echo "    node  : $(node -v)" || true

# ---------------------------------------------------------------- source
say "Getting ytdel"
if [ -f "$PWD/Cargo.toml" ] && grep -q 'name = "ytdel"' "$PWD/Cargo.toml" 2>/dev/null; then
  SRC="$PWD"; echo "    using this checkout"
elif [ -d "$SRC/.git" ]; then
  git -C "$SRC" pull --ff-only >/dev/null 2>&1 || warn "update failed — using current source"
else
  rm -rf "$SRC" 2>/dev/null
  git clone -q --depth 1 "$REPO" "$SRC" || die "clone failed"
fi
export PATH="$HOME/.cargo/bin:$PATH"

# ---------------------------------------------------------------- build
say "Building (first build on a phone can take a few minutes)"
LOGDIR="${TMPDIR:-$HOME/.cache}"; mkdir -p "$LOGDIR" 2>/dev/null || LOGDIR="$HOME"
BUILDLOG="$LOGDIR/ytdel-build.log"
cd "$SRC" || die "cannot enter $SRC"
if ! cargo build --release >"$BUILDLOG" 2>&1; then
  warn "normal build failed — retrying low-memory"
  CARGO_PROFILE_RELEASE_LTO=false cargo build --release >>"$BUILDLOG" 2>&1 \
    || { tail -30 "$BUILDLOG"; die "build failed (log: $BUILDLOG)"; }
fi
BIN="$SRC/target/release/ytdel"
[ -x "$BIN" ] || die "binary missing after build"
echo "    built: $("$BIN" version)"

# ---------------------------------------------------------------- start
say "Starting ytdel"
pkill -f 'target/release/ytdel serve' >/dev/null 2>&1 || true
pkill -f 'release/ytdel --port' >/dev/null 2>&1 || true
sleep 1
mkdir -p "$HOME/ytdel"
LOG="$HOME/ytdel/server.log"
setsid nohup "$BIN" serve --host 0.0.0.0 --port "$PORT" >"$LOG" 2>&1 </dev/null &
sleep 3

# self-check
HEALTH="$(curl -s -m 6 "http://127.0.0.1:$PORT/api/engine" || true)"
if ! printf '%s' "$HEALTH" | grep -q '"ok":true'; then
  warn "server did not answer — log: $LOG"
  tail -12 "$LOG" 2>/dev/null
  die "start failed"
fi

# convenience command
BINDIR="${PREFIX:-/usr/local}/bin"
if [ -w "$BINDIR" ] 2>/dev/null || [ "$TERMUX" = 1 ]; then
  mkdir -p "$BINDIR" 2>/dev/null || true
  printf '#!/bin/sh\nexec %s "$@"\n' "$BIN" > "$BINDIR/ytdel" 2>/dev/null && chmod +x "$BINDIR/ytdel" 2>/dev/null \
    && echo "    command installed: ytdel" || true
fi

LAN="$(ip route get 1 2>/dev/null | awk '{print $7; exit}')"
[ -n "${LAN:-}" ] || LAN="$(hostname -I 2>/dev/null | awk '{print $1}')"

say "Ready"
echo "    on this device : http://127.0.0.1:$PORT"
[ -n "${LAN:-}" ] && echo "    on your wifi   : http://$LAN:$PORT"
echo "    library folder : $HOME/ytdel"
echo "    engine         : yt-dlp $(yt-dlp --version 2>/dev/null)"
echo
echo "    restart later  : ytdel serve --port $PORT"
echo "    stop           : pkill -f 'release/ytdel serve'"
echo "    upgrade        : re-run this installer"
