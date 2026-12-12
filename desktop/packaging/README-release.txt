@NAME@

Nothing to install: everything the app needs is in this download.
The easiest way to get it, and keep it up to date, is PPPSLLC Toolbox:
https://github.com/theowiik/pppsllc-toolbox/releases/latest
Source, docs and keyboard shortcuts: https://github.com/theowiik/pppsllc-toolbox/tree/main/desktop/@APP@


Windows
-------
Unzip the folder anywhere and double-click @APP@.exe.
Keep any .dll files next to it: they are FFmpeg, which PPPSLLC Kubrick uses for video.
The app isn't signed, so Windows SmartScreen may warn the first time:
click "More info", then "Run anyway".


macOS
-----
Drag "@NAME@" into Applications.
The app isn't notarized by Apple, so the first time macOS says it can't be opened.
Either right-click the app, choose Open, then Open again; or run this once in Terminal:

    xattr -dr com.apple.quarantine "/Applications/@NAME@.app"


Linux
-----
Make the AppImage executable and run it:

    chmod +x @APP@-linux-*.AppImage
    ./@APP@-linux-*.AppImage

Without FUSE (some containers), add --appimage-extract-and-run.
Sound goes through ALSA (PipeWire and PulseAudio work through it).


FFmpeg
------
PPPSLLC Kubrick ships with FFmpeg's libraries (https://ffmpeg.org). The Windows and Linux
downloads use the GPL builds from https://github.com/BtbN/FFmpeg-Builds, the macOS download
uses Homebrew's. Their licenses and source are linked from those pages.
