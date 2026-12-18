#!/usr/bin/env bash
# Inspect finished release artifacts before they're published (#29):
#
#   dist/verify-artifacts.sh VERSION [DIR]      (DIR defaults to target/dist)
#
# Checks every artifact for VERSION in DIR (the Linux tarball, the macOS DMG)
# and fails on the first problem in each. release.yml runs it on each
# platform's artifact, on a fresh runner, between the builds and the publish
# job, so a failure stops the release. `just verify-artifacts` runs it on
# target/dist, to reproduce a failure or check a local build.
#
# Linux tarball (any host):
#   - its .sha256 matches;
#   - exactly the expected files, owned by root, with the expected modes;
#     nothing else (no links, no build output, no dotfiles);
#   - the HTML view helper (share/neverlight-mail/html-view): its launcher, a
#     shell script that parses, and the Python sources and lock it runs;
#   - the binaries: ELF for the tarball's architecture, no debug info, no
#     build machine paths; on a Linux host of that architecture, every shared
#     library resolves (the README's runtime packages).
# macOS DMG (macOS host):
#   - its .sha256 matches; the DMG is signed, notarized and stapled;
#   - it holds only NeverlightMail.app and the Applications link;
#   - the app: signed by our Developer ID team with the hardened runtime,
#     notarized and stapled, accepted by Gatekeeper, its version is VERSION,
#     no build machine paths; it launches (with an empty home directory, so
#     it reads no one's config) and stays up.
#   - in its Contents/Helpers, the HTML view helper and the terminal client:
#     each signed as itself by the same team with the hardened runtime, no
#     build machine paths; the helper says hello in protocol 1, the client
#     runs (its usage).
#   - updates: Sparkle in the app, its update key, a signed feed required;
#     appcast.xml offers this DMG, and its signature and the DMG's verify
#     with the app's key (verify-update-signatures.swift).
set -euo pipefail

version=${1:?usage: verify-artifacts.sh VERSION [DIR]}
dir=${2:-target/dist}
team=38HTR6NG9Q
bundle_id=com.neverlight.mail
app_id=com.neverlight.email

checked=0
work=$(mktemp -d)
mounted=""
cleanup() {
    [ -z "$mounted" ] || hdiutil detach -quiet "$mounted" || true
    rm -rf "$work"
}
trap cleanup EXIT

fail() {
    echo "verify-artifacts: $*" >&2
    exit 1
}
ok() { echo "  ok  $*"; }

sha256_of() {
    if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1
}

# The .sha256 next to FILE: one line, "<hash>  <file name>", matching FILE.
check_checksum() {
    local file=$1 sum="$1.sha256" want
    [ -f "$sum" ] || fail "$(basename "$file"): no .sha256 next to it"
    want="$(sha256_of "$file")  $(basename "$file")"
    [ "$(cat "$sum")" = "$want" ] || fail "$(basename "$sum") doesn't match: expected '$want', found '$(cat "$sum")'"
    ok "$(basename "$sum") matches"
}

# Strings that are absolute paths into a home directory: a build machine's
# (/home/runner, /Users/admin). Release builds remap them (#29).
check_no_build_paths() {
    local bin=$1 hits
    hits=$(strings -a "$bin" | grep -E '^/(home|Users)/' | head -3 || true)
    [ -z "$hits" ] || fail "$(basename "$bin") has build machine paths (release builds remap them; see RUSTFLAGS in dist-linux / dist-macos):"$'\n'"$hits"
}

verify_tarball() {
    local tarball=$1 name arch top
    name=$(basename "$tarball" .tar.gz)
    arch=${name##*-linux-}
    top=$name
    echo "Linux tarball: $(basename "$tarball")"
    check_checksum "$tarball"

    # The spec, independent of dist-linux: path, then mode. Directories 0755.
    local expected
    expected=$(
        printf '%s/ 755\n' "$top" "$top/bin" "$top/share" "$top/share/applications" \
            "$top/share/icons" "$top/share/icons/hicolor" "$top/share/metainfo"
        printf '%s 755\n' "$top/bin/neverlight-mail" "$top/bin/neverlight-mail-tui" "$top/install.sh"
        local helper="$top/share/neverlight-mail/html-view"
        printf '%s/ 755\n' "$top/share/neverlight-mail" "$helper" "$helper/src" "$helper/src/nl_html_view"
        printf '%s 755\n' "$helper/nl-html-view"
        printf '%s 644\n' "$helper/pyproject.toml" "$helper/uv.lock"
        for py in __init__ __main__ cli png protocol session snapshot view window wpe; do
            printf '%s 644\n' "$helper/src/nl_html_view/$py.py"
        done
        printf '%s 644\n' "$top/LICENSE-APACHE" "$top/LICENSE-MIT" "$top/README" \
            "$top/share/applications/$app_id.desktop" "$top/share/metainfo/$app_id.metainfo.xml"
        for size in 16 32 48 64 128 256 512; do
            printf '%s/ 755\n' "$top/share/icons/hicolor/${size}x${size}" "$top/share/icons/hicolor/${size}x${size}/apps"
            printf '%s 644\n' "$top/share/icons/hicolor/${size}x${size}/apps/$app_id.png"
        done
    )
    # The archive as it is: path, mode, owner, type. Read, never extracted here.
    local actual
    actual=$(python3 -I - "$tarball" <<'PY'
import sys, tarfile
with tarfile.open(sys.argv[1], "r:gz") as t:
    for m in t.getmembers():
        kind = "dir" if m.isdir() else "file" if m.isfile() else "other"
        name = m.name + ("/" if m.isdir() else "")
        print(f"{name} {m.mode & 0o7777:o} {m.uid}:{m.gid} {kind}")
PY
    )
    local bad
    bad=$(awk '$3 != "0:0" || $4 == "other" || $2 ~ /^[0-9][0-9][0-9][0-9]$/' <<<"$actual")
    [ -z "$bad" ] || fail "entries not owned by root, not plain files or directories, or setuid/setgid/sticky:"$'\n'"$bad"
    if ! diff <(sort <<<"$expected") <(awk '{print $1, $2}' <<<"$actual" | sort) >"$work/list.diff"; then
        fail "the file list or modes differ from the spec (< expected, > in the tarball):"$'\n'"$(grep '^[<>]' "$work/list.diff")"
    fi
    ok "$(wc -l <<<"$actual" | tr -d ' ') entries, as specified: owned by root, modes 755/644"

    tar -xzf "$tarball" -C "$work" "$top/bin" "$top/share/neverlight-mail"
    sh -n "$work/$top/share/neverlight-mail/html-view/nl-html-view" ||
        fail "the HTML view helper's launcher isn't a shell script that parses"
    ok "share/neverlight-mail/html-view: the HTML view helper's launcher parses"
    local bin elf_arch
    case $arch in
    x86_64) elf_arch="x86-64" ;;
    aarch64) elf_arch="ARM aarch64" ;;
    *) fail "unknown architecture '$arch' in $(basename "$tarball")" ;;
    esac
    for bin in "$work/$top/bin/"*; do
        file -b "$bin" | grep -q "^ELF 64-bit LSB pie executable, $elf_arch" ||
            fail "$(basename "$bin") isn't a $arch ELF executable: $(file -b "$bin")"
        ! strings -a "$bin" | grep -qx '\.debug_info' || fail "$(basename "$bin") carries debug info"
        check_no_build_paths "$bin"
        if [ "$(uname -s)" = Linux ] && [ "$(uname -m)" = "$arch" ]; then
            local missing
            missing=$(ldd "$bin" | grep 'not found' || true)
            [ -z "$missing" ] || fail "$(basename "$bin"): shared libraries don't resolve (the tarball README's runtime packages installed?):"$'\n'"$missing"
            ok "bin/$(basename "$bin"): $arch ELF, no debug info, no build paths, libraries resolve"
        else
            ok "bin/$(basename "$bin"): $arch ELF, no debug info, no build paths (libraries checked only on Linux $arch)"
        fi
    done
}

# A program in the app's Contents/Helpers: executable, signed as `identifier`
# by our Developer ID team with the hardened runtime, no build machine paths.
check_embedded() {
    local program=$1 identifier=$2 what=$3 info
    [ -x "$program" ] || fail "the app has no executable Contents/Helpers/$(basename "$program") ($what)"
    codesign --verify --strict "$program" 2>"$work/err" || fail "$what's signature doesn't verify: $(cat "$work/err")"
    info=$(codesign -dv --verbose=2 "$program" 2>&1)
    grep -qx "Identifier=$identifier" <<<"$info" || fail "$what is signed as $(grep '^Identifier=' <<<"$info"), expected $identifier"
    grep -qx "TeamIdentifier=$team" <<<"$info" || fail "$what isn't signed by team $team"
    grep -q "^Authority=Developer ID Application: .* ($team)$" <<<"$info" || fail "$what isn't signed with a Developer ID Application certificate"
    grep -qE '^CodeDirectory .*flags=0x[0-9a-f]*\(.*runtime' <<<"$info" || fail "$what doesn't have the hardened runtime"
    check_no_build_paths "$program"
}

verify_dmg() {
    local dmg=$1 app info
    echo "macOS DMG: $(basename "$dmg")"
    [ "$(uname -s)" = Darwin ] || fail "the DMG checks need macOS"
    check_checksum "$dmg"

    codesign --verify --strict "$dmg" 2>"$work/err" || fail "the DMG's signature doesn't verify: $(cat "$work/err")"
    xcrun stapler validate -q "$dmg" >/dev/null 2>&1 || fail "the DMG has no notarization ticket stapled"
    spctl --assess --type open --context context:primary-signature "$dmg" 2>"$work/err" ||
        fail "Gatekeeper rejects the DMG: $(cat "$work/err")"
    ok "DMG signed, notarized and stapled; Gatekeeper accepts it"

    hdiutil verify -quiet "$dmg" || fail "the DMG's checksum doesn't verify (hdiutil verify)"
    mounted="$work/mnt"
    mkdir "$mounted"
    hdiutil attach -quiet -nobrowse -readonly -noautoopen -mountpoint "$mounted" "$dmg" ||
        { mounted=""; fail "the DMG doesn't mount"; }
    local entries
    entries=$(cd "$mounted" && ls -A | grep -vxE '\.(fseventsd|Trashes|DS_Store|background)' | sort | tr '\n' ' ')
    [ "$entries" = "Applications NeverlightMail.app " ] || fail "the DMG holds '$entries', expected 'Applications NeverlightMail.app'"
    [ "$(readlink "$mounted/Applications")" = /Applications ] || fail "the DMG's Applications isn't a link to /Applications"
    ok "DMG holds NeverlightMail.app and the Applications link"

    app="$mounted/NeverlightMail.app"
    codesign --verify --deep --strict "$app" 2>"$work/err" || fail "the app's signature doesn't verify: $(cat "$work/err")"
    info=$(codesign -dv --verbose=2 "$app" 2>&1)
    grep -qx "TeamIdentifier=$team" <<<"$info" || fail "the app isn't signed by team $team: $(grep -E '^(TeamIdentifier|Authority)=' <<<"$info" | head -2)"
    grep -q "^Authority=Developer ID Application: .* ($team)$" <<<"$info" || fail "the app isn't signed with a Developer ID Application certificate"
    grep -qE '^CodeDirectory .*flags=0x[0-9a-f]*\(.*runtime' <<<"$info" || fail "the app doesn't have the hardened runtime"
    xcrun stapler validate -q "$app" >/dev/null 2>&1 || fail "the app has no notarization ticket stapled (#60)"
    spctl --assess --type execute -vv "$app" 2>"$work/err" || fail "Gatekeeper rejects the app: $(cat "$work/err")"
    grep -q '^source=Notarized Developer ID$' "$work/err" || fail "Gatekeeper accepts the app, but not as notarized: $(cat "$work/err")"
    ok "app signed by $team with the hardened runtime, notarized and stapled; Gatekeeper accepts it"

    # Updates (Sparkle): the app carries the framework and our key and
    # requires a signed feed; the release's appcast.xml offers this DMG, and
    # both signatures verify with the key the app ships (the public key only).
    local feed="$dir/appcast.xml" plist="$app/Contents/Info.plist" size update_key
    [ -d "$app/Contents/Frameworks/Sparkle.framework" ] || fail "the app has no Sparkle.framework"
    update_key=$(plutil -extract SUPublicEDKey raw -o - "$plist" 2>/dev/null) || fail "the app has no SUPublicEDKey"
    [ "$(plutil -extract SURequireSignedFeed raw -o - "$plist" 2>/dev/null)" = true ] ||
        fail "the app doesn't require a signed update feed"
    [ -f "$feed" ] || fail "no appcast.xml beside the DMG"
    size=$(stat -f %z "$dmg")
    grep -qF "url=\"https://github.com/jstelzer/neverlight-mail/releases/download/$version/$(basename "$dmg")\"" "$feed" ||
        fail "appcast.xml doesn't offer this DMG"
    grep -qF "length=\"$size\"" "$feed" || fail "appcast.xml's length isn't the DMG's ($size bytes)"
    xcrun swift "$(dirname "$0")/verify-update-signatures.swift" "$update_key" "$feed" "$dmg" >/dev/null 2>"$work/err" ||
        fail "$(cat "$work/err")"
    ok "app has Sparkle, its update key and a signed feed required; appcast.xml offers this DMG, and both signatures verify with that key"

    # The programs the app carries in Contents/Helpers: the HTML view helper
    # (#36), where crates/html-view's locate() looks, and the terminal
    # client, which people link onto their PATH. Each is started with nothing
    # from this environment, like the app.
    mkdir -p "$work/home"
    local helpers="$app/Contents/Helpers" hello usage
    check_embedded "$helpers/nl-html-view" "$bundle_id.html-view" "the helper"
    hello=$(echo '{"type":"close"}' | env -i HOME="$work/home" CFFIXED_USER_HOME="$work/home" PATH=/usr/bin:/bin \
        "$helpers/nl-html-view" 2>"$work/err" | head -1)
    grep -q '"type":"hello"' <<<"$hello" && grep -q '"protocol":1' <<<"$hello" ||
        fail "the helper doesn't say hello in protocol 1: '$hello' $(cat "$work/err")"
    ok "helper $bundle_id.html-view signed by $team with the hardened runtime, no build paths; it says hello"

    check_embedded "$helpers/neverlight-mail-tui" "$bundle_id.tui" "the terminal client"
    # An argument it doesn't take: it prints its usage and exits, with no
    # terminal to draw on and nothing read.
    usage=$(env -i HOME="$work/home" CFFIXED_USER_HOME="$work/home" PATH=/usr/bin:/bin \
        "$helpers/neverlight-mail-tui" --verify-artifacts 2>&1 >/dev/null || true)
    grep -q '^usage: neverlight-mail-tui' <<<"$usage" || fail "the terminal client doesn't run: '$usage'"
    ok "terminal client $bundle_id.tui signed by $team with the hardened runtime, no build paths; it runs"

    local plist="$app/Contents/Info.plist" got
    got=$(plutil -extract CFBundleIdentifier raw "$plist")
    [ "$got" = "$bundle_id" ] || fail "the app's bundle identifier is $got, expected $bundle_id"
    got=$(plutil -extract CFBundleShortVersionString raw "$plist")
    [ "$got" = "${version#v}" ] || fail "the app's version is $got, expected ${version#v}"
    check_no_build_paths "$app/Contents/MacOS/NeverlightMail"
    ok "app $bundle_id ${version#v}, no build paths"

    # Launch a copy with an empty home directory and nothing from this
    # environment, so it reads and writes no one's config, cache or
    # diagnostics; it must still be running after a few seconds. HOME is the
    # Rust side's home; Foundation ignores it and takes CFFIXED_USER_HOME.
    local copy="$work/launch/NeverlightMail.app" pid
    mkdir -p "$work/launch" "$work/home"
    ditto "$app" "$copy"
    env -i HOME="$work/home" CFFIXED_USER_HOME="$work/home" PATH=/usr/bin:/bin TMPDIR="$work/home" \
        "$copy/Contents/MacOS/NeverlightMail" >"$work/app.log" 2>&1 &
    pid=$!
    sleep 8
    if ! kill -0 "$pid" 2>/dev/null; then
        wait "$pid" && status=0 || status=$?
        fail "the app exited within 8 seconds of launch (status $status):"$'\n'"$(tail -20 "$work/app.log")"
    fi
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    ok "the app launches and stays up"
}

shopt -s nullglob
for tarball in "$dir"/neverlight-mail-"$version"-linux-*.tar.gz; do
    verify_tarball "$tarball"
    checked=$((checked + 1))
done
for dmg in "$dir"/NeverlightMail-"$version"-macos-*.dmg; do
    verify_dmg "$dmg"
    checked=$((checked + 1))
done
[ "$checked" -gt 0 ] || fail "no artifacts for $version in $dir"
echo "verify-artifacts: $checked artifact(s) for $version pass"
