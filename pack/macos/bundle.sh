#!/bin/sh
# Makes ARAvan.app out of what cargo has built for both kinds of processors,
# and from it the disk image for people and the archive for updates.
#   pack/macos/bundle.sh 0.2.0
set -eu
cd "$(dirname "$0")/../.."
version=$1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app="$work/image/ARAvan.app"
mkdir -p dist "$app/Contents/MacOS" "$app/Contents/Resources"

lipo -create -output "$app/Contents/MacOS/aravan" \
    target/aarch64-apple-darwin/release/aravan \
    target/x86_64-apple-darwin/release/aravan

# Apple only takes numbers here, so 0.2.0-rc.1 becomes 0.2.0.
sed -e "s/@VERSION@/${version%%-*}/" -e "s/@SYSTEM@/$MACOSX_DEPLOYMENT_TARGET/" \
    pack/macos/Info.plist > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"

icons="$work/aravan.iconset"
mkdir "$icons"
for side in 16 32 128 256 512; do
    double=$((side * 2))
    sips -z $side $side pack/macos/icon.png --out "$icons/icon_${side}x$side.png" > /dev/null
    sips -z $double $double pack/macos/icon.png --out "$icons/icon_${side}x$side@2x.png" > /dev/null
done
iconutil --convert icns --output "$app/Contents/Resources/aravan.icns" "$icons"
cp dist/licences.txt "$app/Contents/Resources/"

# There is no certificate. This signature only says that nothing is broken, but
# without any at all Apple's own processors refuse to start a program.
codesign --force --sign - "$app"
codesign --verify --strict "$app"

COPYFILE_DISABLE=1 tar -czf "dist/aravan-$version-macos.app.tar.gz" -C "$work/image" ARAvan.app
ln -s /Applications "$work/image/Applications"
# Left to itself, hdiutil makes the image too small for the program. The empty
# space is compressed away.
size=$(du -smA "$work/image" | cut -f1)
echo "the image needs $size MB"
df -h .
hdiutil create -volname ARAvan -srcfolder "$work/image" -size "$((size + 100))m" \
    -ov -format UDZO "dist/ARAvan-$version-macos.dmg"
