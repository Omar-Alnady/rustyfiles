# عمر أفندي / Omar Afandi

A personal build of [rustyfiles](https://github.com/gelenmedya/rustyfiles) (MIT). Everything
rustyfiles does is kept; this build adds a name, a look, and four capabilities on top.

MIT licence and the original copyright notices stay in the tree (`LICENSE`, the headers in the
source files). The rebrand changes the name, the icon and the colours; it does not remove
attribution.

## What this build adds

| # | Feature | State |
|---|---------|-------|
| 1 | Rebrand: name عمر أفندي / Omar Afandi, icon from his photo, theming modes with black and gold as the default ("عمر أفندي مود") | in progress |
| 2 | Always on top: pin the window above everything | upstream has the command (`ToggleAlwaysOnTop`, "Her zaman üstte"); this build exposes it where he can reach it |
| 3 | Batch rename, PowerRename style: find/replace, numbering, regex, preview before applying | upstream has multi-item F2 rename and a bulk rename window; this build adds find/replace + regex + a before/after preview column |
| 4 | Image viewer: zoom, pan, rotate, crop, basic edit, save (like Windows 11 Photos) | to build |
| 5 | Video player on mpv (libmpv): seek, subtitles, speed, playlists | in: films open in mpv when `libmpv-2.dll` sits beside the program (seek strip, space/arrows, speed ladder, CC cycling, next file); music keeps the program's own player |

## Theming: modes are palettes

A mode is a palette, not a hardcoded skin. The layout and shapes stay exactly as they are; a mode
only supplies colours.

- Built-in palettes ship in `themes/`:
  - `عمر أفندي مود` - black and gold, the default
  - `مود نيلي` - deep blue
  - `مود فاتح` - light, warm gold accent
- The format is rustyfiles' own `theme.toml` (`[dark]` / `[light]`, the keys listed in
  `docs/themes.md`), so a mode can be edited as data, shared, and exported with settings.
- The app reads theme folders from its data folder (`%APPDATA%\rustyfiles\themes\`). This build
  seeds the shipped modes there on first run and selects `عمر أفندي مود` by default, so a fresh
  install opens black and gold.

## Where the brand lives (for the rebrand commit)

| What | Where |
|------|-------|
| Program icon (embedded in the exe) | `crates/rf-app/assets/rustyfiles.ico` (read by `crates/rf-app/build.rs`, `rustyfiles.rc`) |
| In-app pictures | `crates/rf-app/assets/rustyfiles.svg`, `rustyfiles.png`, `rustyfiles-wordmark.svg` |
| Window title, About, taskbar name | `crates/rf-app/src/` strings and `crates/rf-app/locales/*.json` |
| Version resource (CompanyName, ProductName, FileDescription) | `crates/rf-app/rustyfiles.rc`, `crates/rf-launcher/build.rs`, `crates/rf-dialog/build.rs`, `crates/rf-elevate/build.rs`, `crates/rf-shellguard/build.rs` |
| Data folder and instance names | `%APPDATA%\rustyfiles`, `RUSTYFILES_*` env vars - left as they are on purpose: renaming them would move his settings and break the launcher |

Internal identifiers (exe name `rustyfiles.exe`, crate names, data folder) stay unchanged so
upstream fixes keep merging and nothing about his existing files moves. The visible layer - name,
icon, colours, About, title bar - is what carries عمر أفندي.

## Icon pipeline

`tools/icon/make_icon.py` turns one source photo into the Windows icon set:

```
python3 tools/icon/make_icon.py            # writes icon-256.png, icon-32.png, icon-16.png, omar-afandi.ico
```

It crops head and shoulders, grades toward the black-and-gold mode (deep blacks, warm highlights,
skin left natural), and writes the .ico at 16, 24, 32, 48, 64, 128 and 256. Replacing the photo
means dropping a new file in and running it again.

## The video player's engine (mpv)

The player is mpv, not a home-made one: `crates/rf-mpv` is a small wrapper over libmpv's C API (loaded at run
time, so the app starts without it and only the player says it is missing), and the build fetches
`libmpv-2.dll` from one pinned mpv Windows build and ships it beside the program with mpv's own licence.

mpv is GPL-2.0-or-later. The DLL is a separate library, unmodified, in the same folder; the program itself stays
MIT. If this build is ever given to someone else, that folder is what carries mpv's licence.

## Build

Windows x64, on GitHub Actions (`.github/workflows/afandi-windows.yml`):

```
cargo build --release --locked -p rf-app -p rf-dialog
```

The workflow zips `rustyfiles.exe`, the dialog DLL and the licence into `OmarAfandi-win64.zip` and,
on a tag `afandi-v*`, publishes it as a release.
