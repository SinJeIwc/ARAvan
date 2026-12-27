#!/bin/sh
# Makes the package for Debian and Ubuntu out of what cargo has built.
#   pack/linux/deb.sh 0.2.0
set -eu
cd "$(dirname "$0")/../.."
# For dpkg everything after a tilde comes before the release itself.
version=$(echo "$1" | tr - '~')
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root="$work/root"

install -D -m 755 target/release/aravan "$root/usr/bin/aravan"
install -D -m 644 pack/linux/aravan.desktop "$root/usr/share/applications/aravan.desktop"
install -D -m 644 apps/desktop/icon/aravan.png \
    "$root/usr/share/icons/hicolor/256x256/apps/aravan.png"
install -D -m 644 dist/licences.txt "$root/usr/share/doc/aravan/copyright"

# It wants to see a source package, so give it an empty one.
mkdir "$work/debian"
touch "$work/debian/control"
needs=$(cd "$work" && dpkg-shlibdeps -O root/usr/bin/aravan | sed 's/^shlibs:Depends=//')

mkdir "$root/DEBIAN"
# The video card and the sharing of the screen are found when they are needed,
# so they are not among the libraries of the program.
cat > "$root/DEBIAN/control" <<END
Package: aravan
Version: $version
Architecture: amd64
Maintainer: ARAvan <https://github.com/SinJeIwc/ARAvan>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $needs, libvulkan1
Recommends: mesa-vulkan-drivers, xdg-desktop-portal, libpipewire-0.3-0
Section: net
Priority: optional
Homepage: https://github.com/SinJeIwc/ARAvan
Description: chat, voice and screen for friends, without servers
 Computers of friends talk to each other directly, and everybody keeps the
 whole history.
END
dpkg-deb --root-owner-group --build "$root" "dist/aravan_$1_amd64.deb"
