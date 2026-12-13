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
# The HTML view helper (Show original): its files, and the venv it makes.
helper="share/neverlight-mail/html-view"
helper_cache="${XDG_CACHE_HOME:-$HOME/.cache}/neverlight-mail/nl-html-view"

refresh() {
    command -v gtk-update-icon-cache >/dev/null 2>&1 \
        && gtk-update-icon-cache -q "$prefix/share/icons/hicolor" 2>/dev/null || true
    command -v update-desktop-database >/dev/null 2>&1 \
        && update-desktop-database -q "$prefix/share/applications" 2>/dev/null || true
}

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$prefix/bin/neverlight-mail" "$prefix/bin/neverlight-mail-tui" "$prefix/bin/nl-html-view" \
        "$prefix/share/applications/$app_id.desktop" \
        "$prefix/share/metainfo/$app_id.metainfo.xml"
    for size in $sizes; do
        rm -f "$prefix/share/icons/hicolor/${size}x${size}/apps/$app_id.png"
    done
    rm -rf "${prefix:?}/$helper" "$helper_cache"
    rmdir "$prefix/share/neverlight-mail" 2>/dev/null || true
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
# The helper: a fresh copy (no files left from an older one), then the link
# the clients and PATH find it by. Its venv is kept: the launcher brings it
# up to date from uv.lock.
rm -rf "${prefix:?}/$helper"
install -Dm755 "$here/$helper/nl-html-view" "$prefix/$helper/nl-html-view"
install -Dm644 "$here/$helper/pyproject.toml" "$prefix/$helper/pyproject.toml"
install -Dm644 "$here/$helper/uv.lock" "$prefix/$helper/uv.lock"
for py in "$here/$helper/src/nl_html_view/"*.py; do
    install -Dm644 "$py" "$prefix/$helper/src/nl_html_view/$(basename "$py")"
done
ln -sfn "../$helper/nl-html-view" "$prefix/bin/nl-html-view"
refresh

echo "Installed Neverlight Mail into $prefix"
command -v uv >/dev/null 2>&1 ||
    echo "Note: Show original needs uv and WPE WebKit 2.0 (see the README)"
case ":$PATH:" in
    *":$prefix/bin:"*) ;;
    *) echo "Note: $prefix/bin is not on your PATH" ;;
esac
