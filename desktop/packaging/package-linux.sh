#!/usr/bin/env bash
# Packages one app's release build for Linux: an AppImage, and the zip PPPSLLC Toolbox installs.
# Files are named <app>-linux-<arch>.<ext>; the release has the version.
#
#   packaging/package-linux.sh APP ARCH FFMPEG_DIR
#
# Run from desktop/ after `cargo build --release -p APP`. FFMPEG_DIR is the shared FFmpeg build
# PPPSLLC Kubrick was linked against (its lib/ is copied in; ignored for PPPSLLC Mozart).
# Needs patchelf, zip, and appimagetool on PATH (or APPIMAGETOOL pointing at it).
# APPIMAGE_RUNTIME can name the AppImage runtime to use; otherwise appimagetool downloads the
# newest. Writes into dist/.
# The rpaths are literal: $ORIGIN is for the dynamic loader, not the shell.
# shellcheck disable=SC2016
set -euo pipefail

app=$1 arch=$2 ffmpeg=$3
# shellcheck source=SCRIPTDIR/apps.sh
. packaging/apps.sh
app_info "$app"
# The library checks below must see only what the package itself provides.
unset LD_LIBRARY_PATH
bin=target/release
dist=dist
mkdir -p "$dist"

# The FFmpeg libraries PPPSLLC Kubrick needs, each made to find its siblings next to itself.
# Only the file the loader asks for (the soname, such as libavcodec.so.63) is copied, as a real
# file: no symbolic links, which zip handles badly and PPPSLLC Toolbox refuses.
copy_ffmpeg_libs() {
    local dest=$1 so copy
    mkdir -p "$dest"
    for so in "$ffmpeg"/lib/lib{avcodec,avdevice,avfilter,avformat,avutil,swresample,swscale,postproc}.so; do
        [[ -e $so ]] || continue # postproc only exists in some builds
        copy="$dest/$(patchelf --print-soname "$so")"
        cp -L "$so" "$copy"
        chmod u+w "$copy" # read-only sources (such as /nix/store) would stay read-only
    done
    for so in "$dest"/*.so*; do
        patchelf --set-rpath '$ORIGIN' "$so"
    done
}

# Fails the build when a binary would not start: a library that is missing from the package.
check_libs() {
    if ldd "$1" | grep -q 'not found'; then
        ldd "$1"
        echo "error: $1 is missing libraries" >&2
        exit 1
    fi
}

# The zip: the binary at the top, FFmpeg in lib/ next to it.
dir="$dist/$app"
rm -rf "$dir"
mkdir -p "$dir"
cp "$bin/$app" "$dir/"
files=("$app")
if uses_ffmpeg "$app"; then
    copy_ffmpeg_libs "$dir/lib"
    patchelf --set-rpath '$ORIGIN/lib' "$dir/$app"
    files+=(lib)
fi
check_libs "$dir/$app"
# It must start from the package (help is printed before any window opens).
"$dir/$app" --help > /dev/null
(cd "$dir" && zip -qr "../$app-linux-$arch.zip" "${files[@]}")
rm -rf "$dir"

# The AppImage: the same binary, with a desktop entry and icon.
appdir="$dist/$app.AppDir"
rm -rf "$appdir"
mkdir -p "$appdir/usr/bin" "$appdir/usr/share/applications" "$appdir/usr/share/icons/hicolor/512x512/apps"
cp "$bin/$app" "$appdir/usr/bin/"
if uses_ffmpeg "$app"; then
    copy_ffmpeg_libs "$appdir/usr/lib"
    patchelf --set-rpath '$ORIGIN/../lib' "$appdir/usr/bin/$app"
fi
check_libs "$appdir/usr/bin/$app"
cat > "$appdir/usr/share/applications/$app.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=$name
Comment=$comment
Exec=$app %f
Icon=$app
Terminal=false
Categories=$categories
StartupWMClass=$app
DESKTOP
cp "packaging/icons/$app.png" "$appdir/usr/share/icons/hicolor/512x512/apps/"
ln -s "usr/share/applications/$app.desktop" "$appdir/$app.desktop"
ln -s "usr/share/icons/hicolor/512x512/apps/$app.png" "$appdir/$app.png"
ln -s "usr/bin/$app" "$appdir/AppRun"
# Extract-and-run: CI machines and containers often have no FUSE.
ARCH=$arch APPIMAGE_EXTRACT_AND_RUN=1 "${APPIMAGETOOL:-appimagetool}" --no-appstream \
    ${APPIMAGE_RUNTIME:+--runtime-file "$APPIMAGE_RUNTIME"} \
    "$appdir" "$dist/$app-linux-$arch.AppImage" | sed 's/^/  /'
rm -rf "$appdir"

ls -lh "$dist"
