<div align="center">
  <img src="assets/icon.png" width="96" alt="">
  <h1>FastScreen</h1>
  <p><b>Select an area. Save a screenshot, or record a video of it.</b></p>
  <p><a href="https://github.com/St3eT/FastScreen/releases/latest">Download</a> for Windows, or try the preview for Linux and Mac</p>
</div>

![Selected area with the toolbar and video options](docs/images/select.png)

## What it does

- **Screenshots:** press PrtSc, drag an area, then save it as PNG or JPEG, or copy it.
- **Drawing:** put arrows, frames and text over a screenshot, or hide a part of it behind coarse squares.
- **Watermark:** repeat your own text over the whole screenshot, for example the name of the person you send it to. If the picture gets around, you can tell whose copy it was. Off by default.
- **Video of the same area:** MP4 at 30 or 60 frames per second, as a small file or in high quality.
- **Sound:** computer sound, a microphone, or both.
- **Control while recording:** pause, stop or discard. The frame and the panel never appear in the video.
- **Ready to paste:** a finished video is on the clipboard as a file.
- **Out of the way:** one small program near the clock that can start when you sign in. It only goes online to look for a new version.
- **Updates itself** (Windows): a new version is downloaded in the background and installed when you agree.
- **Light and dark** appearance, and six languages: Czech, Slovak, English, German, Polish and Spanish.

![Drawing over the selected area](docs/images/draw.png)

![Recording an area](docs/images/record.png)

## Getting started

### Windows

1. Download `FastScreen.exe` from the [latest release](https://github.com/St3eT/FastScreen/releases/latest).
2. Run it. The program is not signed, so Windows may show a warning: choose **More info**, then **Run anyway**. It copies itself to `%LOCALAPPDATA%\Programs\FastScreen`, adds itself to the Start menu and runs from there, so you can delete the downloaded file.
3. Press **PrtSc** or click the lightning icon near the clock.

It is made for Windows 11 and Windows 10 version 2004 or newer. So far it has only been tested on Windows 11.

If another program already uses PrtSc, FastScreen offers a different shortcut.

### Linux (Preview)

> **Preview, not tested on real hardware.** It was only tried on a virtual screen. Please [report](https://github.com/St3eT/FastScreen/issues) what does not work, with your system, desktop and the log `~/.local/state/fastscreen/fastscreen.log`.

1. Install what video and sound need. On Ubuntu 24.04 or newer:

   ```sh
   sudo apt install gstreamer1.0-tools gstreamer1.0-pipewire gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-plugins-ugly gstreamer1.0-libav pulseaudio-utils
   ```

   Other distributions have the same GStreamer plugins under similar names. Screenshots work without them.
2. Download `FastScreen-linux-x86_64.tar.gz` from the [latest release](https://github.com/St3eT/FastScreen/releases/latest), unpack it and run `./FastScreen`.
3. Press **PrtSc** or use the icon near the clock. **On Wayland** (the default in GNOME and KDE), first add a custom shortcut in the keyboard settings of your system that runs the `FastScreen` file. The same shortcut stops a recording.

On Wayland the system asks for permission to take a screenshot and to record a monitor. For a video, choose the monitor with the selected area.

### Mac (Preview)

> **Preview, not tested on real hardware.** Please [report](https://github.com/St3eT/FastScreen/issues) what does not work, with your version of macOS and the log `~/Library/Logs/FastScreen.log`.

1. You need macOS 15 or newer. Download `FastScreen-macos.zip` from the [latest release](https://github.com/St3eT/FastScreen/releases/latest), unpack it and move FastScreen to Applications.
2. Open it. It is not signed by a registered developer, so macOS refuses the first time: go to **System Settings → Privacy & Security** and choose **Open Anyway**.
3. Press **⌘⇧2** or click the icon in the menu bar. The first time, allow FastScreen to record the screen in **Privacy & Security**, then start it again.

After every new version macOS may ask for this permission again.

## Shortcuts

| Key | Action |
|---|---|
| PrtSc | Select an area; stops a running recording |
| Ctrl+S | Save the screenshot |
| Ctrl+C or Enter | Copy the screenshot |
| R | Record the area |
| Ctrl+Z | Undo the last drawing |
| Esc or right click | Finish typing, put the tool away, then cancel |

On a Mac use ⌘ instead of Ctrl, and ⌘⇧2 instead of PrtSc.

A left click on the tray icon opens the selection. A right click opens the menu.

## Settings

![Settings in the dark and light appearance](docs/images/settings.png)

Files go to a `FastScreen` folder in your Pictures and Videos (Movies on a Mac) unless you choose other folders.

## Updates

This is for Windows; the previews for Linux and Mac are updated by hand.

Once a day FastScreen asks GitHub for the latest release. It sends nothing about you or your computer. A newer version is downloaded, checked against the SHA-256 published by GitHub, and installed only after you confirm it. You can turn this off in Settings with **Download new versions automatically**; the program then never connects to the internet.

## Removing it

On Linux and Mac, turn off **Start when signing in** in the menu and delete the program. On Windows, right-click the tray icon and choose **Uninstall…**, or uninstall FastScreen in Windows Settings under **Apps → Installed apps**. Your settings, screenshots and videos stay.

To run it from another place, such as a USB drive, without installing, start it with `FastScreen.exe --portable`.

## Known limits

- A video covers one monitor only and needs an area of at least 64 × 64 pixels.
- Areas larger than 4096 × 2304 are scaled down in the video.
- On Windows 10 the system may draw a yellow border around the recorded monitor.
- On Linux and Wayland the selection covers only the monitor with the mouse, and a desktop scaled above 100 % may give less sharp pictures.
- On Linux the panel shown while recording can appear in the video when there is no room for it outside the selected area.
- If the program or the computer crashes during recording, the unfinished video may not play.

## Building

You need [Rust](https://rustup.rs), on Windows also the Visual Studio C++ build tools.

```sh
cargo build --release
cargo test --lib
```

FastScreen is written in Rust. On Windows and Mac it uses the video encoder of the system, so there is nothing else to install. On Linux it uses GStreamer.
