#!/bin/bash
# Is the runner's image current for main, and are its tokens good? (#69)
#
#   image-status.sh
#
# `just tart-status` shows this; `just tart-check` fails on it. Fails if
# main's image isn't built (building, failed or not tried yet), if the
# runner's token is missing or refused, or if either token has expired. A
# token within 14 days of expiring is a warning. The `github-notify` token
# (notify.sh) is optional.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/lib.sh"
rc=0

state_get() {
    [ -f "$NL_STATE" ] || return 0
    grep -m1 "^$1=" "$NL_STATE" | cut -d= -f2-
}

if commit=$(fetch_ref main) && fp=$(fingerprint "$commit"); then
    image="nl-ci-$fp"
    if image_exists "$image"; then
        echo "image    $image (current for main@${commit:0:12})"
    else
        rc=1
        result=$(state_get result)
        [ "$(state_get fingerprint)" = "$fp" ] || result=""
        case $result in
        building) echo "image    BEHIND: building $image for main@${commit:0:12} since $(state_get time)" ;;
        failed) echo "image    BEHIND: $image for main@${commit:0:12} failed to build at $(state_get time); see runner.log" ;;
        *) echo "image    BEHIND: $image for main@${commit:0:12} not built yet (the runner builds it between jobs)" ;;
        esac
    fi
else
    echo "image    couldn't read main"
    rc=1
fi

# token ACCOUNT required|optional
token() {
    local t hdr status exp left
    if ! t=$(security find-generic-password -s neverlight-ci -a "$1" -w 2>/dev/null); then
        if [ "$2" = required ]; then
            echo "token    $1: MISSING (security add-generic-password -s neverlight-ci -a $1 -w)"
            return 1
        fi
        echo "token    $1: not set (GitHub alerts off)"
        return 0
    fi
    hdr=$(GH_TOKEN=$t gh api -i "repos/$NL_GH_REPO" 2>/dev/null | tr -d '\r')
    status=$(printf '%s\n' "$hdr" | head -1)
    case $status in
    HTTP/*" 200"*) ;;
    *)
        echo "token    $1: REFUSED by GitHub (${status:-no answer}): expired or revoked?"
        return 1
        ;;
    esac
    exp=$(printf '%s\n' "$hdr" | grep -i '^github-authentication-token-expiration:' | cut -d' ' -f2-)
    if [ -z "$exp" ]; then
        echo "token    $1: valid, no expiration"
        return 0
    fi
    left=$((($(date -j -f '%Y-%m-%d %H:%M:%S %Z' "$exp" +%s) - $(date +%s)) / 86400))
    if [ "$left" -lt 14 ]; then
        echo "token    $1: expires $exp, in $left days: renew it"
    else
        echo "token    $1: valid until $exp"
    fi
}
token github required || rc=1
token github-notify optional || rc=1
exit $rc
