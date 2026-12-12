#!/usr/bin/env bash
# Packages one app's release build for macOS: "<Name>.app" in a disk image, plus the zip
# PPPSLLC Toolbox installs. Files are named <app>-macos-<arch>.<ext>, with Rust's arch names
# (aarch64, x86_64); the release has the version.
#
#   packaging/package-macos.sh APP VERSION ARCH
#
# Run from desktop/ after `cargo build --release -p APP` against Homebrew's FFmpeg. Every
# library PPPSLLC Kubrick loads from Homebrew is copied into its bundle and relinked, so
# the app runs on Macs without Homebrew. The apps are signed ad hoc, not notarized.
# Writes into dist/.
set -euo pipefail

app=$1 version=$2 arch=$3
# shellcheck source=SCRIPTDIR/apps.sh
. packaging/apps.sh
app_info "$app"
# Downloads use Rust's arch names, like every other system's.
rust_arch=$arch
if [[ $arch == arm64 ]]; then rust_arch=aarch64; fi
bin=target/release
dist=dist
stage="$dist/$app"
brew_prefix=$(brew --prefix)
min_macos=$(sw_vers -productVersion | cut -d. -f1).0
rm -rf "$stage"
mkdir -p "$stage"

# A library path that has to travel with the app: anything that isn't part of macOS.
is_foreign() {
    case $1 in
        /usr/lib/* | /System/*) return 1 ;;
        *) return 0 ;;
    esac
}

# Where a library a binary names actually lives. Homebrew mostly uses absolute paths, but
# some formulae name their dependencies @rpath/..., which Homebrew links into $prefix/lib.
resolve() {
    local ref=$1
    case $ref in
        @rpath/* | @loader_path/* | @executable_path/*)
            local base=${ref##*/}
            for d in "$brew_prefix/lib" "$brew_prefix"/opt/*/lib; do
                if [[ -e $d/$base ]]; then
                    echo "$d/$base"
                    return
                fi
            done
            echo "error: cannot find $ref" >&2
            return 1
            ;;
        *) echo "$ref" ;;
    esac
}

# The libraries a Mach-O file links, except its own install name.
deps_of() {
    local id
    id=$(otool -D "$1" | tail -n +2 | head -1)
    otool -L "$1" | tail -n +2 | awk '{print $1}' | grep -vxF "${id:-//none//}" || true
}

# Copies every non-system library `exe` needs (recursively) into Frameworks/ and points all
# references at the copies. (A queue file rather than arrays: macOS ships bash 3.2.)
bundle_libs() {
    local exe=$1 fw=$2 queue i=1 file ref src base
    mkdir -p "$fw"
    queue=$(mktemp)
    echo "$exe" > "$queue"
    while file=$(sed -n "${i}p" "$queue") && [[ -n $file ]]; do
        i=$((i + 1))
        for ref in $(deps_of "$file"); do
            is_foreign "$ref" || continue
            src=$(resolve "$ref")
            base=${src##*/}
            if [[ $file == "$exe" ]]; then
                install_name_tool -change "$ref" "@executable_path/../Frameworks/$base" "$file"
            else
                install_name_tool -change "$ref" "@loader_path/$base" "$file"
            fi
            if [[ ! -e $fw/$base ]]; then
                cp -L "$src" "$fw/$base"
                chmod u+w "$fw/$base"
                install_name_tool -id "@loader_path/$base" "$fw/$base"
                echo "$fw/$base" >> "$queue"
            fi
        done
    done
    # Homebrew's own search paths are of no use on another Mac.
    for file in "$fw"/*.dylib "$exe"; do
        for ref in $(otool -l "$file" | awk '/cmd LC_RPATH/{getline; getline; print $2}'); do
            if [[ $ref == "$brew_prefix"* || $ref == /usr/local/* ]]; then
                install_name_tool -delete_rpath "$ref" "$file"
            fi
        done
    done
    echo "  bundled $(find "$fw" -mindepth 1 -maxdepth 1 | wc -l | tr -d ' ') libraries into ${fw#"$stage"/}"
}

icns() {
    local png=$1 out=$2 set
    set=$(mktemp -d)/icon.iconset
    mkdir -p "$set"
    for s in 16 32 128 256 512; do
        sips -z $s $s "$png" --out "$set/icon_${s}x${s}.png" > /dev/null
        sips -z $((s * 2)) $((s * 2)) "$png" --out "$set/icon_${s}x${s}@2x.png" > /dev/null
    done
    iconutil -c icns "$set" -o "$out"
}

make_app() {
    local exe=$1 name=$2 id=$3
    local app="$stage/$name.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    cp "$bin/$exe" "$app/Contents/MacOS/"
    icns "packaging/icons/$exe.png" "$app/Contents/Resources/$exe.icns"
    cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>$id</string>
  <key>CFBundleExecutable</key><string>$exe</string>
  <key>CFBundleIconFile</key><string>$exe</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>$min_macos</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.$4</string>
</dict>
</plist>
EOF
    if [[ "$exe" == pppsllc-mozart ]]; then
        plutil -insert NSMicrophoneUsageDescription -string "Record audio onto a playlist track." "$app/Contents/Info.plist"
    fi
    if uses_ffmpeg "$exe"; then
        bundle_libs "$app/Contents/MacOS/$exe" "$app/Contents/Frameworks"
    fi
    # Nothing may still point into Homebrew, or the app only works on this Mac.
    if find "$app/Contents" -type f \( -perm -u+x -o -name '*.dylib' \) -print0 |
        xargs -0 otool -L | grep -E "^[[:space:]]+($brew_prefix|/usr/local)/"; then
        echo "error: $name still links Homebrew libraries" >&2
        exit 1
    fi
    # Relinking breaks signatures, and Apple Silicon refuses unsigned code: sign ad hoc.
    if [[ -d $app/Contents/Frameworks ]]; then
        codesign --force --sign - "$app"/Contents/Frameworks/*.dylib
    fi
    codesign --force --sign - "$app"
    "$app/Contents/MacOS/$exe" --help > /dev/null
}

make_app "$app" "$name" "com.pppsllc.$app" "$mac_category"

# What PPPSLLC Toolbox installs: the .app at the top of a zip.
(cd "$stage" && zip -qry "../$app-macos-$rust_arch.zip" "$name.app")

# The disk image: the app, a link to Applications to drag it onto, and a README.
readme "$app" > "$stage/README.txt"
ln -s /Applications "$stage/Applications"
# hdiutil sometimes fails with "Resource busy" on CI machines; try again.
for attempt in 1 2 3 4 5; do
    if hdiutil create -volname "$name $version" -srcfolder "$stage" -ov -format UDZO \
        "$dist/$app-macos-$rust_arch.dmg"; then
        break
    fi
    if [[ $attempt == 5 ]]; then exit 1; fi
    sleep 5
done
rm -rf "$stage"
ls -lh "$dist"
