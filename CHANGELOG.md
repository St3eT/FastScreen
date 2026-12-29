# Changelog

Every version has its own section here. Its text becomes the description of the GitHub release.

## 1.6.2

- **Copy** is now the button closest to the mouse. The buttons are in a new order and appear at the corner where you finished dragging, also at the top and on the left. Close is at the far end.

## 1.6.1

- A recording answers at once: the frame and the panel appear right after you start it, gray until the first picture is in. On Windows it also starts sooner, because the video encoder is prepared while you select.
- A screenshot of a window you click no longer contains other windows that lie over it. Windows only.

## 1.6.0

- Copy text from a picture: select an area and press **T** or the new button, and its text is on the clipboard. Useful for error messages, videos and pictures. Windows reads it on your computer, nothing is sent anywhere. Windows only for now.
- The same area again: press the shortcut twice (**PrtSc**, **PrtSc**) and the area you used last is selected. It is also in the menu near the clock, and it is remembered after a restart.
- A video survives a crash. If the program or the computer crashes during a recording, FastScreen completes the video the next time it starts. Only the last moments are missing. Windows and Linux only.

## 1.5.2

- Fixed a crash on Windows: the program could close when you pressed the mouse button with the pen and did not move right away.

## 1.5.1

- A text can be moved right after you type it, and any time later, without turning the text tool off first: just drag it.

## 1.5.0

- Preview for Mac with macOS 15 or newer: screenshots, drawing and video with sound. **It has only been tested automatically, not by a person on a real Mac**, so please report what does not work. How to start it is in the README.
- Pin a screenshot to the desktop: press **P** or the pin button, and the selected picture stays in a small window above the others. Drag it to move it and turn the wheel to make it smaller. Buttons under the mouse copy, save and close it, and the right button closes it too.
- Show clicks and shortcuts in a video, for example for a tutorial. A circle marks each click and shortcuts such as Ctrl+C are written at the bottom. **It is always off, and you turn it on for one recording only.** Only shortcuts and function keys are shown, ordinary typing is not. Windows only for now.
- QR codes: select one, and its text appears with a button to copy it or, for a web address, to open it. Nothing opens by itself.
- Trim a finished video and save the part you want as a new video or as a GIF. Open it with **Edit last video…** in the tray menu, or turn on **Edit after recording** in the video options. The original always stays. Windows only for now.
- Record one window: click it instead of dragging an area. The video follows the window when it moves and does not show what covers it. Windows only for now.
- Camera: a small picture from your camera over the recorded area, which you can drag. It is off until you choose a camera in the video options. Windows only for now, and **not yet tested with a real camera**.
- More drawing tools: line, ellipse, pen, highlighter and numbered steps, in three sizes. Finished shapes can be moved with the mouse, and Ctrl+Y brings back what Ctrl+Z removed.
- Videos of HDR monitors should have the right colors. **This has not been tested on a real HDR monitor yet**, so please report how it looks.

## 1.3.0

- Watermark: your own text, such as the name of the recipient, repeated over the whole screenshot. It is off until you turn it on beside the selection, and the text is remembered. It discourages passing a picture on, but someone determined can still retouch it. Videos cannot have it.
- Settings have a new page, Updates, with your version, the time of the last check and a button to check for a new version right away.
- The preview for Linux tells you when a new version is out.

## 1.2.0

- Preview for Linux: the same screenshots, drawing and video with sound. **It has only been tested automatically, not by a person on a real computer**, so please report what does not work. How to start it and what is different is in the README.
- The tray menu has a new item, Uninstall…, which removes the program after you confirm it. Settings, screenshots and videos stay.
- The buttons have new icons, drawn by the program itself.

## 1.1.0

- Draw over a screenshot before saving or copying it: arrows, frames, text and coarse squares that hide what is under them. The tools are beside the selected area, with six colors and undo.
- New versions are downloaded from GitHub in the background and installed when you agree. You can turn this off in Settings. Version 1.0.0 cannot do this yet, so download this one by hand.
- The downloaded program installs itself: it copies itself to your `Programs` folder, adds a Start menu shortcut and an entry in Installed apps, and closes an older version that is running. The downloaded file can then be deleted. `--portable` runs it without installing.
- Fixed: OK in Settings no longer overwrites the language, appearance or video options changed elsewhere while the window was open.

## 1.0.0

- The program is now called FastScreen. The file to download is `FastScreen.exe`, and new screenshots and videos are named `FastScreen_…`. Your settings and folders stay the same.

Coming from 0.1.0: quit the old version from its tray menu, delete `fastscreen.exe` and start `FastScreen.exe`. It also takes over starting with Windows.

## 0.1.0

First version.

- Select an area with PrtSc or a click on the tray icon, then save it, copy it or record a video of it.
- Screenshots as PNG or JPEG.
- Video as MP4 (H.264 and AAC) at 30 or 60 frames per second, with computer sound, a microphone, the cursor and a countdown. Recording can be paused or discarded.
- Settings window, light and dark appearance, starting with Windows.
- Czech, Slovak, English, German, Polish and Spanish.

Known limits: a video covers one monitor only, very large areas are scaled down to fit 4096 × 2304, and the program is not signed, so Windows may show a warning on the first start.
