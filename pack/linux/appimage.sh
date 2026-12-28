#!/bin/sh
# Makes one file that starts on any Linux out of what cargo has built. The two
# tools are taken in exactly these versions.
#   pack/linux/appimage.sh 0.2.0
set -eu
cd "$(dirname "$0")/../.."
version=$1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

fetch() {
    curl --fail --location --silent --show-error --output "$work/$1" "$2"
    echo "$3  $work/$1" | sha256sum --check --quiet
}
fetch appimagetool \
    https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage \
    ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
fetch runtime \
    https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
    2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d

app="$work/ARAvan.AppDir"
install -D -m 755 target/release/aravan "$app/usr/bin/aravan"
install -D -m 644 dist/licences.txt "$app/usr/share/doc/aravan/licences.txt"
cp pack/linux/aravan.desktop apps/desktop/icon/aravan.png "$app/"
ln -s usr/bin/aravan "$app/AppRun"
ln -s aravan.png "$app/.DirIcon"

# The program looks for libraries here first. Only those are here that a
# desktop may live without. All others belong to the system: the driver of the
# video card uses them too, and ours would be too old for it.
mkdir "$app/usr/lib"
for name in libxkbcommon libxkbcommon-x11 libxcb-xkb; do
    library=$(ldd target/release/aravan | awk -v name="$name.so" 'index($1, name) == 1 { print $3 }')
    cp --dereference "$library" "$app/usr/lib/"
done

chmod +x "$work/appimagetool"
# There may be no FUSE where this runs.
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$work/appimagetool" --no-appstream \
    --runtime-file "$work/runtime" "$app" "dist/ARAvan-$version-x86_64.AppImage"
