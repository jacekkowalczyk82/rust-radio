# rust-radio
Console radio player in RUST

![alt text](image.png)

## Run

Install [mpv](https://mpv.io/) (recommended) or [VLC](https://www.videolan.org/vlc/), plus Rust (stable), then run:

```sh
cargo run --release
```

Select a playback engine with `--engine` (`auto` is the default):

```sh
cargo run --release -- --engine vlc
cargo run --release -- --engine mpv
cargo run --release -- --engine auto
```

You can also use `--engine=vlc`. With a built binary, run `rust-radio --engine vlc`.
In `auto` mode, the app prefers mpv and uses VLC only when mpv is unavailable. An explicitly
selected engine is not replaced by another backend if it cannot start. Run `rust-radio --help`
for the available command-line options.

Pass a station command to start playback immediately, for example `rust-radio :prk` or
`rust-radio :rmf`. With Cargo, use `cargo run -- :prk`. The command uses the aliases in your
station config, just like entering it in the app.

Add `--debug-log` to write application and player diagnostics to `rust-radio.log` beside the
executable. For example, `rust-radio --engine vlc --debug-log`. The log is appended between runs;
VLC/mpv output may include stream details, so review it before sharing.

The first launch creates a configurable station list at
`~/.config/rust-radio/stations.toml` on Linux, `~/Library/Application Support/rust-radio/stations.toml`
on macOS, or `%APPDATA%\rust-radio\stations.toml` on Windows. To use another file, set
`RUST_RADIO_CONFIG` to its path. The starter file is also included as [stations.toml](stations.toml).

## Controls

* Up/Down selects a station; Enter starts it.
* Type `:` followed by a station alias, then Enter, for example `:rmf` or `:yan`.
* Ctrl+S stops playback; Ctrl+P resumes the last station.
* Ctrl+Shift+Up/Down adjusts volume by 10%; on macOS, use Command+Shift+Up/Down. Volume is limited to 0-100%.
* Ctrl++/- also works in terminals that send those key combinations.
* `q` quits; Ctrl+C also quits.

Aliases are configured in `stations.toml`. Add another `[[stations]]` entry with a unique
`alias`, a display `name`, an `icon`, and an HTTP(S) stream `url`. Playback and stream-format
support come from the installed player. The app prefers `mpv` and falls back to VLC if `mpv` is
not installed. HLS and other stream support depends on the installed player's build.

## Build

Build for the current machine with Cargo:

```sh
cargo build --release --locked
```

The helper script also accepts a Rust target triple, for example:

```sh
./scripts/build.sh x86_64-pc-windows-gnu
./scripts/build.sh x86_64-unknown-linux-gnu
```

Cross-builds need the target's linker/toolchain installed. macOS targets require the Apple
SDK, so the included GitHub Actions workflow builds release binaries on native Linux,
Windows, and macOS runners and uploads each binary as an artifact.

### macOS Gatekeeper

The macOS artifact is currently unsigned and may be blocked by Gatekeeper. If you trust the
binary and downloaded it from your own GitHub Actions run, open Terminal in the extracted
artifact directory and run:

```sh
xattr -d com.apple.quarantine ./rust-radio
chmod +x ./rust-radio

brew install mpv
# Or install VLC instead:
brew install --cask vlc
./rust-radio
```

If `xattr` reports that the quarantine attribute is missing, skip that command. Install either
`mpv` or VLC as described above; the radio player does not bundle either backend.

## Configuration

The user config is seeded from [stations.toml](stations.toml) on first launch. A minimal entry:

```toml
[[stations]]
name = "Example Radio"
alias = "example"
icon = "EX"
url = "https://example.com/live.mp3"
```




## Supported radio stations

| Station name | Card icon | Stream URL |
| --- | --- | --- |
| RMF FM | `RMF FM` | `http://31.192.216.5/rmf_fm` |
| VOX FM | `VOX` | `https://waw.ic.smcdn.pl/3990-2.aac` |
| PR 24 | `PR24` | `http://stream3.polskieradio.pl:8080/` |
| Polskie Radio Kierowcow | `PRK` | `https://stream10.polskieradio.pl/prk/rdk.sdp/playlist.m3u8` |
| Program 1 | `PR1` | `https://stream11.polskieradio.pl/pr1/pr1.sdp/playlist.m3u8` |
| Program 2 | `PR2` | `https://stream12.polskieradio.pl/pr2/pr2.sdp/playlist.m3u8` |
| Program 3 | `PR3` | `https://stream13.polskieradio.pl/pr3/pr3.sdp/playlist.m3u8` |
| WNET | `WNET` | `http://audio.radiownet.pl:8000/stream64` |
| Republika | `REP` | `https://stream.radiotvrepublika.pl:8100/mp3` |
| !ANTY! Radio | `!ANTY!` | `http://redir.atmcdn.pl/sc/o2/Eurozet/live/antyradio.livx` |
| Radio ZET | `ZET` | `http://redir.atmcdn.pl/sc/o2/Eurozet/live/audio.livx` |
| ESKA Łódź | `ESKA` | `http://ic1.smcdn.pl/2100-1.aac` |
| Złote Przeboje | `ZŁOTE` | `https://radiostream.pl/tuba8918-1.mp3` |
| Radio Plus | `PLUS` | `https://liveradio.timesa.pl/4100-1.aac/playlist.m3u8` |
| Melo Radio | `MELO` | `http://ml04.cdn.eurozet.pl/mel-ldz.mp3` |
| Eska Rock | `ESKA` | `http://ic1.smcdn.pl/5990-1.mp3` |
| Radio Parada | `PARADA` | `http://stream4.nadaje.com:15274/live` |
| Radio Żak | `ŻAK` | `http://poznan2.radio.pionier.net.pl:8000/pl/radiozak.ogg` |

## Supported Yanosik radio stations

| Station name | Card icon | Stream URL |
| --- | --- | --- |
| Radio Yanosik | `YANOSIK` | `https://stream.rcs.revma.com/7vhveccrnquvv` |
| Radio Yanosik Rock | `ROCK` | `https://stream.rcs.revma.com/whxxccsdp7uvv` |
| Radio Yanosik EDM | `EDM` | `https://stream.rcs.revma.com/s4exa6c6y33vv` |
| Radio Yanosik Love | `LOVE` | `https://stream.rcs.revma.com/8fqn8rr6ktuvv` |
| Radio Yanosik Road | `ROAD` | `https://stream.rcs.revma.com/4r4nzs58rquvv` |
| Radio Yanosik Classic | `CLASSIC` | `https://stream.rcs.revma.com/vhxpw5w3rbpwv` |
| Radio Yanosik 80s | `80S` | `https://stream.rcs.revma.com/uwey4ye0gfcwv` |
| Radio Yanosik 90s | `90S` | `https://n17-eu.rcs.revma.com/v4d29stdpbpwv` |
| Radio Yanosik Disco Polo | `DISCO POLO` | `https://stream.rcs.revma.com/4z2yaey3rbpwv` |
| Radio Yanosik X-MAS | `X-MAS` | `https://stream.rcs.revma.com/b667d2c0qxcwv` |

## RUST-radio controls

Station aliases include `:rmf`, `:vox`, `:prk`, `:zet`, `:zlt`, `:anty`, `:wnet`, and `:yan`.
All station aliases and stream URLs are kept in the editable station config.