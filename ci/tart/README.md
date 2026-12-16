# Self-hosted CI runner: Tart VMs (#49)

The Apple job (`just all (macOS)`) can run on a Mac of ours instead of
GitHub's `xcode-27` runners, whose queue often times out. Every job gets a
fresh [Tart](https://tart.run) VM, deleted when the job ends, so a PR (or a
dependency's `build.rs`) never touches the host.

The host is a Mac mini used for nothing else (#268): anything GitHub can
trigger runs there, never on a laptop someone works on. It holds no
credentials but the runner's two tokens, and no `gh` login.

## How it works

- **Image** `nl-ci-<fingerprint>`: the pinned base image (macOS + Xcode 27.2)
  plus the pinned toolchain and runner (`pins.env`, `provision.sh`), with
  `just all` already run once for main, so every dependency is compiled in
  `~/nl-target` (jobs use it through `CARGO_TARGET_DIR`).
- **Fingerprint**: a hash of `pins.env`, `provision.sh`, `rust-toolchain.toml`,
  `mise.toml`, `mise.lock` and `Cargo.lock` at main. When main changes any of
  them, the runner builds a new image before its next job and deletes the old
  one. The same inputs always give the same image; nothing upgrades inside it.
- **Host and guest**: only the scripts `just tart-install` copied to the host
  run there. What comes from the commit being built stays data on the host
  (`pins.env` is parsed for `BASE_IMAGE` alone, never sourced) and runs only
  inside the VM (`provision.sh`).
- **Runner service** (`runner.sh`, launchd): for each job, clones the image,
  starts it, registers a single-use runner (label `neverlight-tart`), waits for
  it to run one job, then deletes the VM. The GitHub token stays on the host;
  the VM only gets a one-time registration. A VM idle for 6 hours is replaced,
  so new images get picked up.
- **Workflow**: `apple.yml`, and `release.yml`'s macOS and iOS jobs (#55),
  run on `vars.APPLE_RUNNER` when it's set, on GitHub's `xcode-27` when it
  isn't. Release jobs get the signing secrets in their own fresh VM, as on
  hosted runners; only maintainers can trigger them. Fork PRs go to GitHub's, but a fork's PR
  runs its own copy of the workflow and could name `neverlight-tart`. The
  gate is the repo setting **Require approval for all external
  contributors** (Settings → Actions → General; on since #50): no fork PR
  workflow runs until you approve it. Before approving, check whether it
  touches `.github/workflows/`. A VM is deleted after its job and never sees
  the token.
- **Network** (#51): every VM, jobs and image builds, runs on
  [Softnet](https://github.com/cirruslabs/softnet): the internet only. The LAN
  is blocked, and so is this Mac (Softnet allows the host by default; the
  rules in `lib.sh` block it except DNS, which the VM resolves through it).
  So a hostile `build.rs` can reach the internet, as on a hosted runner, but
  not your router, NAS or this Mac's SSH. `tart exec` doesn't use the VM's
  network and still works.
- **Source in the image**: the build unpacks the commit with `git archive` and
  makes it a repo as clean as a checkout (`export-repo.sh`) before
  `provision.sh` runs `just all`, whose checks read git. `just
  tart-export-check`, part of `just check`, does the same to HEAD on every PR
  and fails unless the result matches HEAD (#69); otherwise a change could
  break only the image build, after merge, as #64 did.
- **Build results** (#69, `notify.sh`): a failed build used to show only in the
  log, since the runner keeps serving jobs from the previous image and retries
  hourly. Each result now goes to `image-state` in the service's home (read
  by `tart-status` and `tart-check`), and a failure to a macOS notification.
  With the optional `github-notify` token (setup step 4), it also becomes a
  `tart/image` commit status on the commit built, and an issue labelled
  `tart-image`, opened by a failure and closed by the next good build. It
  alerts once per image, not on every retry. The issue has no log excerpt,
  since the repo is public and the log has this Mac's paths.
- **Pins**: the weekly Tart pins workflow (`check-pins.sh`) fails when a pin is
  behind. Bump it in `pins.env` (MISE_VERSION together with the workflows'
  `mise-action` version) in a PR; once merged, the runner rebuilds.

## Setup (once)

0. The host: a Mac used for nothing else, logged in automatically (Tart runs
   VMs in the user session, so the runner needs one after every restart),
   that never sleeps and restarts after a power cut:
   `sudo pmset -a sleep 0 disksleep 0 autorestart 1`. Install Homebrew, then
   `brew install gh` (the runner and `tart-status` call `gh api` with the
   keychain token; no `gh auth login`), clone this repo over HTTPS and run
   `mise install` in it. Every step below works over ssh.
1. Install Tart: `brew install cirruslabs/cli/tart`. Shorten the DHCP lease so
   many short-lived VMs don't run out of addresses:
   `sudo defaults write /Library/Preferences/SystemConfiguration/com.apple.InternetSharing.default.plist bootpd -dict DHCPLeaseTimeSecs -int 600`
2. Install Softnet and make it setuid root (Tart starts it from launchd, where
   it can't ask for a password), then pin it, since an upgrade installs a copy
   without the bit:
   `brew install cirruslabs/cli/softnet`,
   `sudo chown root "$(realpath "$(which softnet)")" && sudo chmod u+s "$(realpath "$(which softnet)")"`,
   `brew pin softnet`. `just tart-check` says whether it's ready; without it
   the runner starts no VMs and logs why. A passwordless `sudo` rule for
   softnet would also work, but `/opt/homebrew` is yours, not root's, so
   anything running as you could swap the file and get root.
3. A fine-grained GitHub token for this repo only, with **Administration:
   read and write** (to create single-use runners). Store it in the login
   keychain (it prompts for the token):
   `security add-generic-password -s neverlight-ci -a github -w`. Over ssh
   the keychain is locked ("User interaction is not allowed"): unlock it
   first in the same session, `security unlock-keychain
   ~/Library/Keychains/login.keychain-db`. The runner reads it in the
   logged-in session, where it's unlocked.
4. Optional, for build alerts on GitHub: a second fine-grained token for this
   repo only, with **Commit statuses** and **Issues: read and write** (nothing
   else; the runner's token stays as it is). Store it as
   `security add-generic-password -s neverlight-ci -a github-notify -w`.
   Without it the runner logs "GitHub alerts off" and does everything else.
5. `just tart-image`: builds main's image (about 70 GB pulled the first time,
   then a full `just all` inside the VM). The service would do this itself;
   doing it by hand shows the output.
6. `just tart-install`: copies the host scripts to
   `~/Library/Application Support/neverlight-ci/bin` and starts the service.
   Rerun it after changing `runner.sh`, `build-image.sh`, `lib.sh` or
   `notify.sh`.
7. In the repo's Settings → Secrets and variables → Actions → Variables, set
   `APPLE_RUNNER` to `neverlight-tart`.

## Day to day

- `just tart-status`: service state, whether main's image is built
  (`image-status.sh`: current, or behind because it's building, failed or not
  tried yet), the tokens and their expiry, VMs, recent log
  (`~/Library/Logs/neverlight-ci/runner.log`, which `tail -f` follows; job
  output in `~/Library/Application Support/neverlight-ci/job.log`).
- `just tart-check`: fails unless everything is current: softnet ready,
  main's image built, tokens accepted and unexpired (a warning 14 days
  ahead), every pin the newest upstream.
- Off and on: `just tart-toggle [on|off|toggle|status]`, or the app
  `just tart-toggle-app` builds (`~/Applications/Neverlight CI Runner.app`;
  each launch toggles and shows a notification). Both run the installed
  `toggle.sh`. Off deletes `APPLE_RUNNER`, so new Apple jobs go to GitHub's
  runners, then drains the service without waiting: an idle VM stops at
  once, a running job finishes first. It stays off across logins. On starts
  the service and sets `APPLE_RUNNER` again. The variable goes through your
  `gh` login; if that fails, the notification says to change it by hand. The
  runner's host has no `gh` login, so there: change `APPLE_RUNNER` in the
  repo's settings (or with `gh variable` from your own machine), and run
  `tart-toggle` for the service.
  `just tart-install` turns the service on but leaves the variable as it is.
- Mac going offline: turn the runner off (above), or Apple checks wait for
  it.
- `just tart-install` (rerun) and `just tart-uninstall` drain the service
  first: an idle VM stops at once, a running job finishes, then the service
  stops. Ctrl-C while it waits leaves the service taking no new jobs until
  `just tart-install` runs again. `tart-uninstall` leaves the images;
  `tart delete` them. Stopping the service by hand (`launchctl bootout`) is
  the hard stop: it deletes the VM even mid-job (#53).
- The Mac must stay awake and logged in (Tart runs VMs in the user session).
- At most two macOS VMs run at once (Apple's license); the service runs one.
