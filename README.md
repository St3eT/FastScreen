<div align="center">
  <img src="assets/icon.png" width="96" alt="">
  <h1>FastScreen</h1>
  <p><b>Select an area. Save a screenshot, or record a video of it.</b></p>
  <p><a href="https://github.com/St3eT/FastScreen/releases/latest">Download for Windows</a></p>
</div>

![Selected area with the toolbar and video options](docs/images/select.png)

## What it does

- **Screenshots:** press PrtSc, drag an area, then save it as PNG or JPEG, or copy it.
- **Drawing:** put arrows, frames and text over a screenshot, or hide a part of it behind coarse squares.
- **Video of the same area:** MP4 at 30 or 60 frames per second, as a small file or in high quality.
- **Sound:** computer sound, a microphone, or both.
- **Control while recording:** pause, stop or discard. The frame and the panel never appear in the video.
- **Ready to paste:** a finished video is on the clipboard as a file.
- **Out of the way:** one small `.exe` near the clock that can start with Windows. It only goes online to look for a new version.
- **Updates itself:** a new version is downloaded in the background and installed when you agree.
- **Light and dark** appearance, and six languages: Czech, Slovak, English, German, Polish and Spanish.

![Drawing over the selected area](docs/images/draw.png)

![Recording an area](docs/images/record.png)

## Getting started

1. Download `FastScreen.exe` from the [latest release](https://github.com/St3eT/FastScreen/releases/latest).
2. Run it. The program is not signed, so Windows may show a warning: choose **More info**, then **Run anyway**. It copies itself to `%LOCALAPPDATA%\Programs\FastScreen`, adds itself to the Start menu and runs from there, so you can delete the downloaded file.
3. Press **PrtSc** or click the lightning icon near the clock.

It is made for Windows 11 and Windows 10 version 2004 or newer. So far it has only been tested on Windows 11.

If another program already uses PrtSc, FastScreen offers a different shortcut.

## Shortcuts

| Key | Action |
|---|---|
| PrtSc | Select an area; stops a running recording |
| Ctrl+S | Save the screenshot |
| Ctrl+C or Enter | Copy the screenshot |
| R | Record the area |
| Ctrl+Z | Undo the last drawing |
| Esc or right click | Finish typing, put the tool away, then cancel |

A left click on the tray icon opens the selection. A right click opens the menu.

## Settings

![Settings in the dark and light appearance](docs/images/settings.png)

Files go to `Pictures\FastScreen` and `Videos\FastScreen` unless you choose other folders.

## Updates

Once a day FastScreen asks GitHub for the latest release. It sends nothing about you or your computer. A newer version is downloaded, checked against the SHA-256 published by GitHub, and installed only after you confirm it. You can turn this off in Settings with **Download new versions automatically**; the program then never connects to the internet.

## Removing it

Right-click the tray icon and choose **Uninstall…**, or uninstall FastScreen in Windows Settings under **Apps → Installed apps**. Your settings, screenshots and videos stay.

To run it from another place, such as a USB drive, without installing, start it with `FastScreen.exe --portable`.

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

FastScreen is written in Rust and uses the video encoder built into Windows, so there is nothing else to install.
