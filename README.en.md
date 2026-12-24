<div align="center">

![Logo](README_CARD.jpeg)

[Русский](README.md) | **English**

A video player and photo viewer in one application for Linux. Written in Rust, with a GTK4 and libadwaita interface; video is played by libmpv.

![GTK](https://img.shields.io/badge/gtk-icon?style=for-the-badge&logo=gtk&logoColor=white&labelColor=%236DA252&color=%236DA252)
![Rust](https://img.shields.io/badge/rust-icon?style=for-the-badge&logo=rust&logoColor=white&labelColor=%23B44514&color=%23B44514)

The project is in development. It is tested on Arch Linux with Wayland (niri compositor) and an AMD graphics card.

![Wayland](https://img.shields.io/badge/wayland-icon?style=for-the-badge&logo=wayland&logoColor=white&labelColor=%23FF8800&color=%23FF8800)
![I use Arch btw](https://img.shields.io/badge/archlinux-icon?style=for-the-badge&logo=archlinux&logoColor=white&labelColor=%231793D1&color=%231793D1)


90% of the application was written by AI, because I don't know Rust well.

![Claude](https://img.shields.io/badge/claude-icon?style=for-the-badge&logo=claudecode&logoColor=white&labelColor=%23D97757&color=%23D97757)
![VibeCode](https://img.shields.io/badge/vibecode-icon?style=for-the-badge&logo=OpenCode&logoColor=white&labelColor=%23262261&color=%23262261)

</div>

## Features

### Video

- All formats and codecs supported by mpv and FFmpeg
- Hardware decoding through VA-API
- Audio and subtitle track selection, external subtitles
- Encoding selection for old subtitles (Windows-1251, KOI8-R)
- Resume playback and automatic switch to the next file
- File information: codec, resolution, bitrate, dropped frames
- List of videos in the current folder

### Photos and animations

- JPEG, PNG, GIF, WebP, AVIF, HEIC, JPEG XL, SVG, TIFF and others through glycin
- Camera RAW (CR2, CR3, NEF, ARW, DNG, RAF and others), PSD, XCF and several more formats through ImageMagick in an isolated sandbox
- Zoom, pan, rotate, animation

### Photo editor

- Pen, marker, arrow and box, with any color and width
- Undo and redo, rotation
- Saving to PNG, JPEG or WebP; by default next to the original, as `name-edited`
- The application asks about unsaved changes before opening another file or closing

Draw with the left mouse button. Move a zoomed photo with the middle button or while holding `Ctrl`.

A saved copy has no EXIF (date taken and location), its color depth is 8 bit, and only the current frame of an animation is saved.

### Settings

- Decoding: hardware acceleration mode, threads, deinterlacing
- Video: scaling algorithms, deband, HDR tone mapping, brightness, contrast, saturation, gamma
- Audio: output device, channels, passthrough, volume normalization, equalizer
- Subtitles: font, size, color, position, preferred languages
- Your own `mpv.conf` for any other mpv option

### Interface language

English and Russian. The system language is used by default; you can change it in Settings, on the "General" page.

## Limitations

- No true HDR output: HDR video is converted to SDR.
- No frame interpolation.
- One file is opened at a time; folders cannot be opened yet.
- Images decoded through ImageMagick are limited to 16,000 pixels per side.

## Installation (Arch Linux, x86_64)

### One command

```bash
curl -fsSL https://raw.githubusercontent.com/jalioba/PrismCodec/master/install.sh | bash
```

The script builds a package from source and installs it with `pacman`. It asks for your `sudo` password and for confirmations. The build takes a few minutes.

To read the script before running it:

```bash
curl -fsSL https://raw.githubusercontent.com/jalioba/PrismCodec/master/install.sh -o install.sh
```

```bash
less install.sh
```

```bash
bash install.sh
```

### Manually with makepkg

```bash
git clone https://github.com/jalioba/PrismCodec.git
```

```bash
cd PrismCodec/packaging/arch
```

```bash
makepkg -si
```

### Extra formats

For RAW, PSD, XCF and HEIC photos:

```bash
sudo pacman -S --needed --asdeps imagemagick libraw libheif
```

### Updating and removing

To update, run the installation again. To remove:

```bash
sudo pacman -R prismcodec
```

## Running from source without installing

```bash
sudo pacman -S --needed rust base-devel gtk4 libadwaita mpv glycin bubblewrap mesa
```

If you already use `rustup`, you do not need the `rust` package.

```bash
git clone https://github.com/jalioba/PrismCodec.git
```

```bash
cd PrismCodec
```

```bash
cargo run --release -- path/to/file
```

## Keyboard shortcuts (they also work with the Russian layout)

| Key | Action |
|---|---|
| `Ctrl+O` | Open a file |
| `Ctrl+,` | Settings |
| `F` or double click | Fullscreen |
| `Esc` | Leave fullscreen |
| `Q` | Close |
| `Page Up` / `Page Down` | Previous / next file |

In video:

| Key | Action |
|---|---|
| `Space` | Pause |
| `←` / `→` | Seek 5 seconds |
| `↑` / `↓` | Volume |
| `M` | Mute |
| `I` | File information |

In photos:

| Key | Action |
|---|---|
| `←` / `→` or `Space` | Previous / next photo |
| `+` / `-` | Zoom in / out |
| `0` | Fit to window |
| `1` | Actual size |
| `R` | Rotate |
| `E` | Draw on the photo |

In the editor:

| Key | Action |
|---|---|
| `Ctrl+Z` | Undo |
| `Ctrl+Y` or `Ctrl+Shift+Z` | Redo |
| `Ctrl+S` | Save as |
| `Esc` | Finish editing |

## Application files

| Path | Contents |
|---|---|
| `~/.config/prismcodec/settings.toml` | Settings from the window |
| `~/.config/prismcodec/mpv.conf` | Your own mpv options |
| `~/.local/state/prismcodec/` | Saved playback positions |

Options from `mpv.conf` override the settings from the window and apply after a restart.

## Plans

- Publishing to the AUR

## License

[Apache License 2.0](LICENSE)
