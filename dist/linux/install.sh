#!/bin/sh
# Install Neverlight Mail from this release tarball.
#
#   ./install.sh                # into ~/.local
#   PREFIX=/usr/local sudo -E ./install.sh
#   ./install.sh --uninstall
set -eu

prefix="${PREFIX:-$HOME/.local}"
here="$(cd "$(dirname "$0")" && pwd)"
app_id="com.neverlight.email"
sizes="16 32 48 64 128 256 512"

refresh() {
    command -v gtk-update-icon-cache >/dev/null 2>&1 \
        && gtk-update-icon-cache -q "$prefix/share/icons/hicolor" 2>/dev/null || true
    command -v update-desktop-database >/dev/null 2>&1 \
        && update-desktop-database -q "$prefix/share/applications" 2>/dev/null || true
}

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$prefix/bin/neverlight-mail" "$prefix/bin/neverlight-mail-tui" \
        "$prefix/share/applications/$app_id.desktop" \
        "$prefix/share/metainfo/$app_id.metainfo.xml"
    for size in $sizes; do
        rm -f "$prefix/share/icons/hicolor/${size}x${size}/apps/$app_id.png"
    done
    refresh
    echo "Removed Neverlight Mail from $prefix"
    exit 0
fi

install -Dm755 "$here/bin/neverlight-mail" "$prefix/bin/neverlight-mail"
install -Dm755 "$here/bin/neverlight-mail-tui" "$prefix/bin/neverlight-mail-tui"
install -Dm644 "$here/share/applications/$app_id.desktop" "$prefix/share/applications/$app_id.desktop"
install -Dm644 "$here/share/metainfo/$app_id.metainfo.xml" "$prefix/share/metainfo/$app_id.metainfo.xml"
for size in $sizes; do
    icon="share/icons/hicolor/${size}x${size}/apps/$app_id.png"
    install -Dm644 "$here/$icon" "$prefix/$icon"
done
refresh

echo "Installed Neverlight Mail into $prefix"
case ":$PATH:" in
    *":$prefix/bin:"*) ;;
    *) echo "Note: $prefix/bin is not on your PATH" ;;
esac
