# Changelog

## 1.11.0

- The size presets and your own MB limit now apply to pictures and PDFs too, not only video and audio.
- PDF tools: keep, reorder or delete pages, split a file, or join several. Deleted pages are removed from the new file.
- "What's hidden in this file": click the GPS, EXIF or META label to see the details a file carries, and check that the cleaned copy no longer has them.

## 1.0.9

- Share links now expire: after 1 day unless you pick 1 hour or "until ByteTrim closes".
- The share window shows how many downloads there have been.
- Preview and working files are kept in folders other users on the computer cannot open.
- Releases are now checked for Rust packages with known vulnerabilities.

## 1.0.8

- Recent results: the last files ByteTrim made, ready to drag out, copy or show in their folder.

## 1.0.7

- Drag a finished file straight into another app.
- See the likely size and resolution of each video or audio file before encoding, with a warning when it will look bad.
- ByteTrim no longer runs an ffmpeg or cloudflared that merely sits next to it, and uses its own downloaded copy first.
- Its own copies of FFmpeg and cloudflared are now kept up to date.

## 1.0.6

- Fixed: on Windows, an installed copy that updated itself still showed its old version in "Installed apps" and to winget.

## 1.0.5

- Video tools on each video: remove the sound, save it as MP3, or rotate, mirror, crop and resize.
- Save a part of a video as a GIF from the timeline.
- Dropping a folder on the Convert tab now adds the files inside.
- A screen error now shows a message with a way out instead of a blank window, and the app can still update itself.
- Every release is now opened twice on all three systems before it is published.

## 1.0.4

- Fixed: 1.0.3 opened to a blank window from the second launch on. A blank 1.0.3 cannot update itself, so download 1.0.4 and run it over the old one. Your settings are kept.
- New Convert tab: change video, audio and pictures into other formats, including every format your FFmpeg can write.

## 1.0.3

- Right-click "Compress with ByteTrim" in the file manager. A small popup shows progress and where the results went, or it can run silently with a notification. Turn it off in Settings.
- Cut videos and audio on a timeline with thumbnails.
- Paste copied files or a screenshot with Ctrl+V, and copy results back.
- Compare images before and after, side by side on one picture.
- Save your own named presets.
- Time left while encoding, and a notification when a job finishes out of sight.
- Fixed: the "Keep from" fields no longer wrap onto two lines.

## 1.0.2

- Preview 5 seconds of a video, compressed with your current settings, before encoding all of it. Compare it with the original, pick where it starts and see the estimated size.
- Closing the window now asks: Exit, or Close to tray. In the tray ByteTrim reopens instantly and share links stay active.
- Opening ByteTrim while it is running brings back the same window.
- Updates now show a progress bar inside the app, then ByteTrim restarts itself. You will see this from the next update onwards.
- Linux: the desktop shortcut no longer needs "Allow Launching", and it has the ByteTrim icon. Old shortcuts are replaced.
- macOS: no desktop link is made to the temporary copy macOS runs a freshly downloaded app from.

## 1.0.1

- Linux `.deb` updates download into a private folder before installing.

## 1.0.0

- First release.
