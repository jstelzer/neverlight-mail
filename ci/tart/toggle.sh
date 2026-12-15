#!/bin/bash
# Turn the CI runner off and on without reinstalling it, e.g. from an
# Automator app or a Shortcut (README, "Day to day"). `just tart-install`
# copies it to the service's bin/; run it from there:
#
#   toggle.sh off      repo variable APPLE_RUNNER deleted (new Apple jobs go to
#                      GitHub's runners), then the service drains: an idle VM
#                      stops at once, a running job finishes first. Stays off
#                      across logins (the drain file is kept).
#   toggle.sh on       drain file removed, service started, APPLE_RUNNER set.
#   toggle.sh toggle   whichever of the two it isn't now.
#   toggle.sh status   prints the state.
#
# It never waits for a job: "off" returns at once and the service exits when
# its job ends. Each change shows as a macOS notification too. The variable
# goes through your own `gh` login; if that fails, the runner still changes
# and the notification says to set the variable by hand.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/lib.sh"
. "$here/notify.sh"

# Automator and Shortcuts start with a bare PATH.
PATH="$HOME/.local/share/mise/shims:/opt/homebrew/bin:$PATH"
LABEL=${NL_CI_LABEL:-neverlight-tart}
SVC="gui/$(id -u)/com.neverlight.ci-runner"
PLIST="$HOME/Library/LaunchAgents/com.neverlight.ci-runner.plist"
DRAIN="$NL_HOME/drain"
TITLE="Neverlight CI runner"

pid() { launchctl print "$SVC" 2>/dev/null | awk '$1 == "pid" { print $3 }'; }

say() {
    printf '%s\n' "$1"
    mac_notify "$TITLE" "$1"
}

variable() {
    case $1 in
    set) gh variable set APPLE_RUNNER --repo "$NL_GH_REPO" --body "$LABEL" >/dev/null 2>&1 ;;
    delete)
        # Already gone counts as done; a failed lookup doesn't.
        local vars
        gh variable delete APPLE_RUNNER --repo "$NL_GH_REPO" >/dev/null 2>&1 && return 0
        vars=$(gh variable list --repo "$NL_GH_REPO" 2>/dev/null) || return 1
        ! printf '%s\n' "$vars" | grep -q '^APPLE_RUNNER[[:space:]]'
        ;;
    esac
}

turn_off() {
    local note=""
    variable delete || note=" Couldn't delete APPLE_RUNNER (gh): delete it by hand, or Apple checks wait for this Mac."
    mkdir -p "$NL_HOME"
    touch "$DRAIN"
    if [ -n "$(pid)" ]; then
        say "Off: no new jobs; a running job finishes, then it stops.$note"
    else
        say "Off.$note"
    fi
}

turn_on() {
    local note=""
    rm -f "$DRAIN"
    if launchctl print "$SVC" >/dev/null 2>&1; then
        launchctl kickstart "$SVC"
    elif [ -f "$PLIST" ]; then
        launchctl bootstrap "gui/$(id -u)" "$PLIST"
    else
        say "Not installed: run \`just tart-install\` from the checkout."
        exit 1
    fi
    variable set || note=" Couldn't set APPLE_RUNNER (gh): set it to $LABEL by hand."
    say "On.$note"
}

status() {
    if [ -e "$DRAIN" ]; then
        [ -n "$(pid)" ] && echo "off (finishing a job)" || echo "off"
    elif [ -n "$(pid)" ]; then
        echo "on"
    else
        echo "on, but the service isn't running (just tart-status)"
    fi
}

case ${1:-toggle} in
off) turn_off ;;
on) turn_on ;;
toggle) if [ -e "$DRAIN" ]; then turn_on; else turn_off; fi ;;
status) status ;;
*)
    echo "usage: $0 [on|off|toggle|status]" >&2
    exit 2
    ;;
esac
