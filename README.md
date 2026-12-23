<div align="center">
  <img src="assets/icon.png" width="96" alt="">
  <h1>Fastscreen</h1>
  <p><b>Select an area. Save a screenshot, or record a video of it.</b></p>
  <p><a href="https://github.com/St3eT/Fastscreen/releases/latest">Download for Windows</a> · <a href="README.cs.md">Česky</a></p>
</div>

![Selected area with the toolbar and video options](docs/images/select.png)

## What it does

- **Screenshots:** press PrtSc, drag an area, then save it as PNG or JPEG, or copy it.
- **Video of the same area:** MP4 at 30 or 60 frames per second, as a small file or in high quality.
- **Sound:** computer sound, a microphone, or both.
- **Control while recording:** pause, stop or discard. The frame and the panel never appear in the video.
- **Ready to paste:** a finished video is on the clipboard as a file.
- **Out of the way:** one small `.exe` near the clock that can start with Windows. It never connects to the internet.
- **Light and dark** appearance, and six languages: Czech, Slovak, English, German, Polish and Spanish.

![Recording an area](docs/images/record.png)

## Getting started

1. Download `fastscreen.exe` from the [latest release](https://github.com/St3eT/Fastscreen/releases/latest) and put it where you want to keep it.
2. Run it. The program is not signed, so Windows may show a warning: choose **More info**, then **Run anyway**.
3. Press **PrtSc** or click the lightning icon near the clock.

It is made for Windows 11 and Windows 10 version 2004 or newer. So far it has only been tested on Windows 11.

If another program already uses PrtSc, Fastscreen offers a different shortcut.

## Shortcuts

| Key | Action |
|---|---|
| PrtSc | Select an area; stops a running recording |
| Ctrl+S | Save the screenshot |
| Ctrl+C or Enter | Copy the screenshot |
| R | Record the area |
| Esc or right click | Cancel |

A left click on the tray icon does the same as PrtSc. A right click opens the menu.

## Settings

![Settings in the dark and light appearance](docs/images/settings.png)

Files go to `Pictures\Fastscreen` and `Videos\Fastscreen` unless you choose other folders.

## Known limits

- A video covers one monitor only and needs an area of at least 64 × 64 pixels.
- Areas larger than 4096 × 2304 are scaled down in the video.
- On Windows 10 the system may draw a yellow border around the recorded monitor.
- If the program or the computer crashes during recording, the unfinished video may not play.

## Building

You need [Rust](https://rustup.rs) with the Visual Studio C++ build tools.

```powershell
cargo build --release
cargo test --lib
```

Fastscreen is written in Rust and uses the video encoder built into Windows, so there is nothing else to install.
