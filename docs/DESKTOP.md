# Desktop-first milestone
The Linux desktop prototype uses GTK 4.8 or later and GStreamer `playbin` with `gtk4paintablesink`.

## Slint migration build

The in-progress Slint application is a separate workspace package while GTK remains the verified reference:

```sh
cargo run --locked -p iptv-desktop-slint
gst-inspect-1.0 glsinkbin
```

Open **Favorites** to refresh and browse the active portal's favorites alongside your local bookmarks. The **Favorites** category in Live TV, Movies, and TV Series refreshes the relevant list. Both views show cached favorites offline. The heart and star buttons manage local bookmarks for the active profile.

On WSL, the app detects the environment and defaults to Mesa software GL to avoid crashes in the D3D12-backed OpenGL driver. To override the default, set `LIBGL_ALWAYS_SOFTWARE=0`; to force software rendering elsewhere, run:

```sh
LIBGL_ALWAYS_SOFTWARE=1 cargo run --locked -p iptv-desktop-slint
```

It uses Slint 1.19.1 with GStreamer 0.25. On Linux the winit window renderer requires OpenGL ES/EGL; on Windows it uses Slint's normal winit renderer selection. The preferred video path uses GStreamer OpenGL texture interop. If the GStreamer GL sink plugin or context interop is unavailable, Slint falls back to bounded CPU RGBA frames at up to 1280×720; the Linux window renderer still requires OpenGL ES/EGL. On Windows the portable CPU surface is selected at compile time, without Linux EGL dependencies. Embedded video and playback are not yet validated on X11 or Wayland. Slint saves sidebar and window-size/maximized preferences in `slint-layout.json` in the existing data directory. The selected portal remains in `portal.json`; other saved portals are stored in `saved-portals/` with the same keyring/private-file format. Removing a saved portal deletes credentials only, not its cached library or downloads. GTK uses only the active portal and does not maintain Slint's inactive archive; manage multiple saved accounts from Slint. Window position is restored on X11 when available; Wayland window placement is managed by the compositor. This package is not yet a replacement for the GTK application; see [M7 verification](M7-VERIFICATION.md) for implemented behavior and remaining acceptance work.

```
sudo apt install libgtk-4-dev libgstreamer1.0-dev gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-libav
gst-inspect-1.0 gtk4paintablesink
cargo run -p iptv-desktop
```
Install gtk4paintablesink separately if the distribution does not package it; verify the plugin before launching. Only use authorized portal credentials. Open **Portal settings** to save your portal URL, device credentials, and profile. The portal URL can be a base URL from the Python app, a client page such as `/stalker_portal/c/`, or a full `/server/load.php` URL. **Save** works offline and keeps the settings available when you reopen the app. The app tries to connect at startup using your saved settings. Use **Connect** to retry or apply edits. The app displays connection errors and opens cached categories from the saved account while connecting. It keeps a keyring reference in `portal.json` when a desktop Secret Service and `secret-tool` are available. On other systems it can save to the user-only `portal.json` beside `library.sqlite` in the GLib user data directory. Saving an existing file on a system with a keyring migrates the settings.

Live TV, Movies, and Series open with no category selected. Choose a category to load its titles. **Refresh catalog** reloads the selected category or, when no category is selected, the category names. **Everything** synchronizes visible categories and displays cached titles while synchronization proceeds. Refreshing Everything forces a refresh. Open **Manage categories…** in the current section to hide or show categories for your profile.

To play an episode, select the show and click **Play / Browse series**. Select a season and click Open / Play (or double-click); select an episode and do the same. Use **Back to seasons** to switch seasons. The player saves progress for movies and individual episodes.

To capture input, dropdown, and category save diagnostics, close the running app and start it with `IPTV_DESKTOP_DEBUG=1 cargo run -p iptv-desktop 2>&1 | tee /tmp/iptv-desktop.log`. The trace records event types, widget types, and category counts.

The section, category, and sort menus open below the toolbar inside the main window. This avoids the [Wayland popup stacking issue in WSLg](https://github.com/microsoft/wslg/issues/1299) while letting GTK choose its normal display backend.

The desktop also supports title filtering, sorting, local favorite and watched toggles, movie details, and playback controls. The roadmap covers the remaining desktop work.

## Native Windows build (x64)

Install the current stable Rust MSVC toolchain, Visual Studio 2022 Build Tools with Desktop development with C++ and a Windows SDK, and both matching x86-64 MSVC [GStreamer runtime and development installers](https://gstreamer.freedesktop.org/download/) (complete installation including plugins). Do not mix MinGW libraries with MSVC. FFmpeg on PATH is optional for downloads/recording.

In a new PowerShell terminal, set the actual GStreamer installation directory (the example is a system-wide install; older installations may use C:\gstreamer):

```powershell
rustup default stable-x86_64-pc-windows-msvc
$gst = 'C:\Program Files\gstreamer\1.0\msvc_x86_64'
$env:Path = "$gst\bin;$env:Path"
$env:PKG_CONFIG_PATH = "$gst\lib\pkgconfig"
pkg-config --modversion gstreamer-1.0 gstreamer-app-1.0 gstreamer-video-1.0
gst-inspect-1.0 playbin
gst-inspect-1.0 appsink
gst-inspect-1.0 videoconvert
gst-inspect-1.0 videoscale
gst-inspect-1.0 hlsdemux
gst-inspect-1.0 tsdemux
gst-inspect-1.0 avdec_h264
gst-inspect-1.0 avdec_aac
cargo build --locked -p iptv-desktop-slint
cargo test --locked -p iptv-desktop-slint -p iptv-core -p iptv-library -p iptv-providers
cargo run --locked -p iptv-desktop-slint
```

Use package-specific commands: GTK is still a Linux reference frontend, not a Windows requirement. If pkg-config cannot locate GStreamer, verify the development installer and PATH ordering. If Windows reports missing DLLs, verify the matching runtime bin directory on PATH. GStreamer 1.26.11 MSVC x64 is the initial Windows CI SDK.

If the app opens but playback reports a missing plug-in, run the playback checks above from the same PowerShell session you use to launch it. HLS and MPEG-TS playback use `hlsdemux` and `tsdemux` from GStreamer Bad Plug-ins. The Libav plug-in supplies the H.264 and AAC software decoders. With the official MSVC runtime, modify the installation and select the complete plug-in set. For an existing MSYS2 UCRT64 GStreamer installation, install `mingw-w64-ucrt-x86_64-gst-plugins-bad` and `mingw-w64-ucrt-x86_64-gst-libav` into that UCRT64 installation. Restart the player after adding plugins. [GStreamer plug-in troubleshooting](https://gstreamer.freedesktop.org/documentation/frequently-asked-questions/troubleshooting.html)

Windows stores application data under %LOCALAPPDATA%\iptv-player (or %USERPROFILE%\AppData\Local\iptv-player if LOCALAPPDATA is unset); an explicit XDG_DATA_HOME overrides the location. Windows uses the existing JSON credential fallback in the user profile, protected by inherited filesystem ACLs, not Windows Credential Manager. Do not put this directory in a shared location. Existing Linux keyring references cannot be moved to Windows without re-entering credentials. Video uses bounded 1280×720 RGBA system-memory frames; native zero-copy GPU presentation is not implemented on Windows.

Windows acceptance remains pending a native build and interactive playback check: save/reopen portal settings, switch profiles, play Live TV, movies and episodes, seek, resize, fullscreen, restart and resume, and stop/switch streams. Check downloads/recording separately with FFmpeg.

## M3 personalization test controls
- Profiles: create, rename, switch and delete an inactive profile (type its exact name to confirm). Profile choice is saved to portal settings; catalog sort is persisted per profile.
- Personal library: recently watched, continue watching, continue series, recently tuned, local favorites and cached portal favorites. Choose a row and Play / Continue. Refresh reloads the selected view. Favorite and watched actions apply to selected titles; add selected items to a named collection.
- Collections: create, rename, delete, add the selected catalog title, remove a member, reorder and play/browse members. Collections are local to the active profile.
- Sync portal favorites and Toggle portal favorite use the account-level Stalker lists for channels, movies, and series. The ordinary Favorite action is local to the current profile.
- In the series browser, select an episode or season to mark/unmark it. Mark through applies across known seasons. Mark series and Unmark series refresh the hierarchy before updating known episodes. Favorite episode and Refresh progress operate on the active series; Continue series refreshes and plays the earliest unwatched episode, resuming it when applicable.
- History is populated after 30 seconds of actual playback or on completion. Short VOD sessions can still resume. The watched threshold is 90% and checkpoints run every 10 seconds.

## M4 playback verification

Run `cargo test --locked --workspace`, then launch the desktop with an authorized portal account and check these cases.

1. Play a seekable movie. Pause and resume, drag the seek control, use both skip buttons and change speed. Check the status for position, duration and available decoder information. Stop and reopen the movie to check resume.
2. Open a stream with multiple audio and subtitle tracks. Check the selected tracks, change audio, enable a subtitle and turn subtitles off. Seek and verify that the manual selection stays active. Save preferred language codes in **Languages** and reopen the stream to verify they apply.
3. Tune from the live TV sidebar, then use **Previous** and **Next** with an excluded category between visible channels. Open **Program guide**, check Now and Next and force a refresh. With a cached guide and an unavailable portal, verify that the guide identifies the cached result.
4. Play an episode. Verify that the sidebar opens its season and selects the episode. Check adjacent episode navigation across seasons and finish an episode with **Auto next episode** enabled. Repeat with the preference disabled and select **Next** manually after playback ends.
5. Enter fullscreen and use Escape to restore the sidebar and catalog controls. Change volume, mute and aspect, switch profiles and return to confirm that playback settings are independent and persist across a restart.
6. Interrupt a running stream. Check for a single automatic reconnect after an eligible stream error, then use **Retry** after a terminal failure. Stop while opening or change profiles while an episode is ending and confirm that the old stream does not start afterward.

## M5 downloads and recording

Series browsing supports **Download episode**, **Download season**, and **Download whole series**. The batch actions fetch the complete requested scope before committing queue entries.

Install FFmpeg and put it on `PATH`. The desktop saves the original video and audio streams in Matroska files in the app's `downloads` data directory. New files use the movie title, the series title followed by `-S01E02`, or the channel name followed by the local recording start time. The portal account shares saved files and the transfer queue across its profiles. Playback progress remains specific to each profile.

- Select a movie and click **Download / Record**. For an episode, open its season and click **Download episode**. Open **Downloads** to follow progress, cancel a download, or retry a failed or canceled one. Queued downloads wait for their portal account to connect. An interrupted download starts again from the beginning.
- Select a live channel and click **Download / Record**. One live recording can run alongside a movie or episode download. In **Downloads**, select the recording and click **Stop and save recording**. Closing the app normally also finalizes an active recording.
- Select a saved file and click **Play saved file**. This works when the portal is unreachable and the saved portal settings are still present. **Remove…** deletes a selected saved file after confirmation.

Run the workspace tests, the loopback fixture test and the GTK offline playback test.

```sh
cargo test --locked --workspace
cargo test --locked -p iptv-core captures_http_movie_hls_episode_and_live_recording -- --ignored
cargo test --locked -p iptv-desktop plays_saved_episode_from_downloads_with_portal_disconnected -- --ignored
```

The loopback fixture uses FFmpeg and FFprobe. The GTK test needs a display and GStreamer video plugins. For desktop verification with an authorized portal, queue a movie and an episode, then record and save a live channel while a download runs. Restart while a download is pending and check that the queue continues after reconnecting. With the portal offline, reopen the app and play all three saved files. Seek in the movie or episode, stop, and reopen it to verify resume. Remove a saved file and check that it disappears from the queue and disk.

### Slint visual layout

The production Slint frontend uses logical window dimensions, a compact icon rail on narrow windows, a responsive Continue Watching grid, and a browse/player toggle when Live TV cannot fit three panes. Display scaling is managed by Slint and the platform. For diagnosing high-DPI behavior, compare the normal launch with `SLINT_SCALE_FACTOR=1 LIBGL_ALWAYS_SOFTWARE=1 cargo run --locked -p iptv-desktop-slint`; the scale override is diagnostic only. See [M7 verification](M7-VERIFICATION.md) for the screen-size acceptance matrix.
