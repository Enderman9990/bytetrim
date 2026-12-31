# ByteTrim

A small, fast desktop app that shrinks media to a size you choose, removes
private metadata, converts between formats and does quick video edits. Built with Tauri 2, Rust, React and Tailwind CSS. Files are
processed on your computer.

ByteTrim is free and open source under the [MIT License](LICENSE).

![ByteTrim Demo](assets/showcase.gif)

[Watch or download the full 1080p 60 fps demo with sound](https://cdn.jsdelivr.net/gh/Enderman9990/bytetrim@main/assets/showcase.mp4)

[Download](https://github.com/Enderman9990/bytetrim/releases/latest) ·
[Features](#features) · [Install](#install) · [Documentation](#documentation) ·
[Build from source](#build-from-source)

![ByteTrim after trimming a video and a photo](docs/screenshots/queue.png)

| Drop files | Custom settings | Share a link |
| --- | --- | --- |
| ![Empty window](docs/screenshots/empty.png) | ![Custom settings open](docs/screenshots/custom.png) | ![Share dialog](docs/screenshots/share.png) |

## Features

**Shrink**

- **Exact target size** for video and audio: presets (9.5, 24, 48 MB) or any
  number. The result is measured, and re-encoded lower if it went over.
- **Quality mode** (CRF 18-32), H.264 (CPU or GPU), H.265 and AV1, resolution
  (including automatic) and frame-rate caps, 2-pass encoding.
- **PDF** compression: image DPI, quality and grayscale.
- **Size limits for pictures and PDFs** as well, from the same presets.
- **5-second preview** for video and **before/after compare** for images.
- **My presets**: save your settings under a name.

**Edit and convert**

- **Cut timeline**: pick the part to keep from a strip of thumbnails, or save it
  as a GIF.
- **Video tools**: remove the sound or save it as MP3; rotate, mirror, crop and
  resize.
- **PDF tools**: keep, reorder or delete pages, split a file, or join several.
- **Convert**: a second tab that turns video, audio and pictures into other
  formats, including every format your FFmpeg can write.

**Privacy and sharing**

- **Metadata wiping**: EXIF, GPS, camera serials, XMP and container tags.
  *Strip only* does it without recompressing.
- **What's hidden in this file**: see the location, camera and author details
  before cleaning, and check the cleaned copy afterwards.
- **Share links**: send results through a temporary Cloudflare tunnel, active
  only while ByteTrim is running.

**Everyday**

- **Right-click compress**: "Compress with ByteTrim" in your file manager, with a
  small popup or silently. On Windows 11 it is under "Show more options".
- **Clipboard**: Ctrl+V adds copied files or a screenshot; copy results straight
  back.
- **Close to tray**: keep it running in the background so it reopens instantly.
- **Drag out** a finished file into Discord, email or a folder.
- **Recent results**: find the last files you made, even after restarting.
- **Size estimate** before encoding, with a warning when it will look bad.
- **Auto-update** from GitHub Releases, verified by SHA-256.

| Type | Input |
| --- | --- |
| Video | mp4, mov, mkv, webm, avi, m4v, ts, flv, wmv |
| Audio | mp3, wav, flac, m4a, aac, ogg, opus |
| Image | png, jpg, webp, heic, heif, tiff, bmp |
| Document | pdf |

The table is what **Trim** accepts. **Convert** takes anything your FFmpeg can
read.

HEIC is read but not written; it is saved as JPEG unless you only strip it.
Originals are never changed: results get a new name ending in `_trimmed`,
`_converted`, `_edited`, `_muted`, `_audio`, `_clip`, `_pages`, `_part` or
`_merged`.

## Install

Download from [Releases](https://github.com/Enderman9990/bytetrim/releases/latest).
The builds are not code-signed, so your system may warn you the first time.

### Windows (x64)

Run `ByteTrim_<version>_x64-setup.exe`, or use the portable
`bytetrim-windows-x64.exe` (needs the WebView2 runtime, included with
Windows 10/11). If SmartScreen appears, choose **More info > Run anyway**.

Or install it with winget (once the package has been accepted there):

```powershell
winget install Enderman9990.ByteTrim
```

### macOS (Apple Silicon)

Open the `.dmg` and drag ByteTrim to **Applications**. If macOS says the app is
damaged or cannot be checked:

```sh
xattr -cr /Applications/ByteTrim.app
```

Intel Macs are not supported.

### Linux (x86_64)

ByteTrim is listed in the
[AppImage catalog](https://appimage.github.io/ByteTrim/). Download the AppImage
from there or from Releases, then run:

```sh
chmod +x bytetrim-linux-x86_64.AppImage && ./bytetrim-linux-x86_64.AppImage
```

or `sudo apt install ./ByteTrim_<version>_amd64.deb`.

## Use

1. Drop files or folders onto the window.
2. Pick a size, or **Strip only**. **Custom** opens the detailed settings.
3. Press **Trim Files**. Reveal a result in its folder, or **Share** them all.

To change format instead, open the **Convert** tab, drop files, choose a format
and press **Convert**. For quick edits, press the wrench on a video.

Shortcuts: `Ctrl/Cmd+O` adds files, `Ctrl/Cmd+V` pastes, `Ctrl/Cmd+Enter` trims.

## Documentation

### Size targets

Sizes use decimal units: 1 MB is 1,000,000 bytes. ByteTrim works out the video
and audio bitrates from the duration, encodes, then measures the file. If it is
over the target it encodes again at a lower bitrate. A file that cannot fit is
reported as an error and removed, never saved as a success.

Results are never bigger than the original: a file that already fits, or would
grow, keeps its original quality (metadata is still removed). This does not apply
when you ask for a conversion, such as another format. With **Auto** resolution,
very low targets shrink the picture and frame rate before giving up, and the
error tells you the smallest size that would work.

Pictures and PDFs follow the same limit. A picture that is over it gets a
lower quality first and a smaller size after that (PNG is only resized). A PDF
gets smaller, more compressed images. If it still cannot fit, ByteTrim saves the
smallest version and says so: text and drawings in a PDF cannot be shrunk this
way.

| Preset | Target |
| --- | --- |
| Discord | 9.5 MB |
| Social | 24 MB |
| Nitro | 48 MB |

Clicking a preset restores the standard settings at that size. **Custom** brings
back the settings you last changed.

### Settings

| Setting | What it does |
| --- | --- |
| Aim for | A file size, or a quality level (CRF 18-32, lower is sharper) |
| Resolution | Auto picks a size that stays sharp at the target; or Original, 1080p, 720p, 480p (shorter side) |
| Frame rate | Original, 60 or 30 fps (never raises it) |
| Codec | Auto (H.264, or VP9 for WebM), H.264 CPU/GPU, H.265, AV1 |
| Speed | Fast, Balanced, Max Quality |
| Format | MP4, WebM, MKV or Keep Original |
| Audio | 192k, 128k, 64k or mute; audio files can become MP3, Opus or AAC |
| 2-Pass | More accurate sizing where the codec supports it |
| Image format and quality | Keep Original, WebP, JPEG, PNG; PNG, TIFF and BMP are lossless |
| PDF | Image DPI, image quality, grayscale (applies to JPEG images inside) |

Settings and theme are saved automatically and kept across updates.

### Removing metadata

With **Strip EXIF / GPS** on, outputs carry no EXIF, GPS, camera or container
tags. **Strip only** removes them without recompressing:

- Video and audio streams are copied. Cover art and data tracks are dropped.
- JPEG, PNG and WebP pixels are untouched; only the rotation flag is kept.
- HEIC metadata is blanked in place. TIFF is rewritten losslessly.
- PDF document information and XMP are removed.

Colour profiles are kept so images look the same.

### Cutting a clip

Press the scissors on a video or audio row and type where to start and stop
(`90`, `1:30` or `1:02:03`). With **Strip only**, cuts land on the nearest
keyframe.

### Video tools and GIFs

The wrench on a video row removes the sound, saves it as MP3, or saves a
rotated, mirrored, cropped or resized copy. To make a GIF, open the timeline
(press the scissors, then the film strip), choose a part of up to 60 seconds and
press **Save as GIF**.

### Updates

On launch ByteTrim asks GitHub for the latest release, downloads it, checks the
SHA-256 GitHub publishes, replaces itself and offers a restart. The checksum
detects a corrupted download; the builds are not signed. On Linux, the `.deb`
install asks for your password. If the window fails to draw, ByteTrim shows an
error and still installs a newer release on its own.

### Network use

Your files stay on your computer unless you share them. ByteTrim connects only
to check for updates, to download missing tools, and to run a share link.

### Troubleshooting

| Problem | Try |
| --- | --- |
| "FFmpeg missing" | Press **Retry** on the download bar, or choose your own binary from the FFmpeg badge |
| Target too small | Raise the target, cut a shorter clip, or lower the resolution |
| H.264 GPU unavailable | Choose a CPU codec |
| Share link does not open at once | Wait a few seconds for the new address to resolve |
| Password-protected PDF | Remove the password first |

Animated images are not supported, and only the first page of a TIFF is kept.

## What happens on first launch

- If FFmpeg or cloudflared are missing, ByteTrim downloads them into its own
  data folder and checks their SHA-256. FFmpeg comes from
  [gyan.dev](https://www.gyan.dev/ffmpeg/builds/) (Windows) or
  [martin-riedl.de](https://ffmpeg.martin-riedl.de/) (macOS, Linux);
  cloudflared from [Cloudflare](https://github.com/cloudflare/cloudflared/releases).
  They are separate programs under their own licenses. A custom FFmpeg can be
  chosen from the FFmpeg badge.
- A desktop shortcut is created, once.

## Sharing

A share link is public: anyone who has it can download those files while
ByteTrim is open and sharing, until the link expires. It lasts 1 day unless you
pick 1 hour or "until ByteTrim closes", and the window counts the downloads. The address contains a random token. Press
**Stop sharing** when you are done. Speed depends on your upload connection;
Cloudflare's quick tunnels carry no uptime guarantee.

**A Cloudflare link is active only while ByteTrim is running.** Choosing
**Close to tray** when you close the window keeps ByteTrim, and the link,
running. **Exit**, **Stop sharing**, or shutting the computer down ends it.

## Build from source

Needs Node 22+, stable Rust and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
npm ci
npm run tauri dev
npm run tauri build
```

Tests (media tests are skipped unless FFmpeg is found):

```sh
npm run build
cd src-tauri && cargo test
```

Pushing a tag such as `v1.0.0` tests, builds and publishes all three platforms.

## Project layout

| Path | Contents |
| --- | --- |
| `src/` | React interface |
| `src-tauri/src/` | Rust: compression, metadata, sharing, updates |
| `.github/workflows/` | Tests, builds and releases |

## Contributing

Bug reports and pull requests are welcome through
[GitHub Issues](https://github.com/Enderman9990/bytetrim/issues).

## License

[MIT](LICENSE). Copyright (c) 2026 Enderman9990.

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io),
certificate by [SignPath Foundation](https://signpath.org).

**Status:** not yet approved. Releases are currently unsigned.

### Team roles

| Role | Members |
| --- | --- |
| Committers and reviewers | [Enderman9990](https://github.com/Enderman9990) |
| Approvers | [Enderman9990](https://github.com/Enderman9990) |

Changes from anyone else are reviewed before they are merged. Signed builds are
made from this repository by GitHub Actions, and each signing request is approved
by hand.

### Privacy

ByteTrim processes your files on your computer and has no accounts, analytics or
telemetry. It connects to other systems only:

- on launch, to ask [GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement)
  for a newer release, which it then downloads;
- to download FFmpeg (from [gyan.dev](https://www.gyan.dev/ffmpeg/builds/) or
  [martin-riedl.de](https://ffmpeg.martin-riedl.de/)) and cloudflared (from
  GitHub) when they are missing, and to keep those copies up to date;
- when you share files, through a
  [Cloudflare](https://www.cloudflare.com/privacypolicy/) tunnel, so that people
  with the link can download them.

As with any connection, those services see your IP address.

### Changes to your system

ByteTrim creates a desktop shortcut once, and adds "Compress with ByteTrim" to
the right-click menu for your user account. You can turn the menu entry off in
**Settings**.

### Uninstall

First turn off the right-click menu in **Settings**, then:

- **Windows:** uninstall ByteTrim from **Settings > Apps**, or delete the
  portable `.exe`.
- **macOS:** move ByteTrim to the Trash.
- **Linux:** delete the AppImage, or remove the package with your package manager.

Delete the desktop shortcut if it remains. Downloaded tools and settings are in
folders named `io.github.enderman9990.bytetrim` in your user's application data folders.

