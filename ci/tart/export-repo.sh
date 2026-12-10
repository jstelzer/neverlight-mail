#!/bin/bash
# Make an unpacked `git archive` export a repo as clean as a checkout (#69):
#
#   export-repo.sh DIR
#
# build-image.sh runs it in the VM on main's export, before provision.sh runs
# `just all`, whose checks read git: the file-size check lists tracked files,
# and the FFI bindings check (#64) fails on any `git status` entry, staged
# ones included. `just tart-export-check` runs it on HEAD's export and checks
# the result matches HEAD, so a PR that breaks this fails its own checks.
set -euo pipefail
cd "$1"
git init -q
git add -A
git -c user.name=nl-ci -c user.email=nl-ci@localhost -c commit.gpgsign=false commit -q -m export
