#!/usr/bin/env bash
# Everything that has to be true before a change is worth keeping.
# One command, so "is it broken?" is answerable rather than a matter of trust.
set -uo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"

fail=0
# GATE_SHARD="k/n" (the GitHub gate, .github/workflows/gate.yml): shard 0 runs the checks and the
# Rust lane and no browser suite, and shards 1 to n-1 share the suites, each taking every
# (n-1)-th; every shard builds what it needs. A suite beside the Rust build on a four-core
# runner was starved: five WebKit suites failed there that pass alone (11 Dec). Unset, everything
# runs here, as always.
SHARD_K=0; SHARD_N=1
if [ -n "${GATE_SHARD:-}" ]; then SHARD_K=${GATE_SHARD%%/*}; SHARD_N=${GATE_SHARD##*/}; fi
seen=0
step() {
  case "$1" in
    "frontend build") ;;
    *) [ "$SHARD_K" = 0 ] || return 0 ;;
  esac
  run_step "$@"
}
run_step() {
  printf '\n\033[1m── %s ──\033[0m\n' "$1"; shift
  if "$@"; then printf '\033[32mok\033[0m\n'; else printf '\033[31mFAILED\033[0m\n'; fail=1; fi
}

# The machine has many cores and these checks are independent of one another, so they run side by
# side: the Rust lane beside the web lane, and the browser checks in a pool. Each browser is several
# processes, so the pool is half the cores; CHECK_JOBS changes it. Results print in this file's order.
# Nothing here measures time: the frame-budget checks are perf.yml's, by hand, where a busy
# machine can't fail them.
JOBS=${CHECK_JOBS:-$(( $(nproc) / 2 ))}; [ "$JOBS" -ge 1 ] || JOBS=1
out=$(mktemp -d)
names=() cmds=() pids=() again=()
pooled() {
  local name=$1; shift
  seen=$((seen + 1))
  if [ "$SHARD_N" -gt 1 ]; then [ $(( (seen - 1) % (SHARD_N - 1) + 1 )) -eq "$SHARD_K" ] || return 0; fi
  local i=${#names[@]}; names+=("$name"); cmds+=("$(printf '%q ' "$@")")
  while :; do
    local live=0 p; for p in "${pids[@]}"; do kill -0 "$p" 2>/dev/null && live=$((live + 1)); done
    [ "$live" -lt "$JOBS" ] && break; wait -n "${pids[@]}" 2>/dev/null
  done
  ( "$@" >"$out/$i.log" 2>&1; echo $? >"$out/$i.rc" ) &
  pids+=($!)
}

# The browser suites (.uiverify/<name>.mjs), each run in Chromium (the engine WebView2 is, on
# Windows) and in WebKit (WebKitGTK's sibling, on Linux). Only what a bug there would cost someone
# data or trust: a write kept, sent once and never dropped, a sync that can't undo an edit,
# sign-in and what Apple sends to their phone, what a connected app may do, deletes that ask and
# can be undone, Apple's shapes written as the iPhone writes them, and the app still opening.
# Layout, pixels, words, motion and timing are not tested here (.github/CONTRIBUTING.md, Tests).
# The longest first, so the rest fill in beside them and the gate's shards come out even.
SUITES=(
  old-storage app-window settings-connections-approval photos settings-connections notes-follow updates
  calendar-repeat photos-albums csp undo-delete calendar-edits intake settings-free-up
  notes-compose contacts-fields contacts-instant photos-shared settings-connections-add
  drive-upload notes-formatted notes-open-quiet photos-hidden-lock device-approval
  calendar-custom-repeat calendar-instant calendar-alerts calendar-optimistic settings-export
  settings-backup notes-locked reminders-current reminders-detail-writes report-problem
  contacts-merge contacts-vcard drive-delete drive-paste-clash drive-nav reminders-tick
  notes-flush notes-autosave-quiet notes-trash notes-shared notes-link-schemes notes-merge
  notes-table-typing reminders-instant reminders-repeat-end photos-show-over photos-search-place
  drive-delete-uploading signin-resume signin-code-route security-key signout
  reveal-addressed outbox-pending pending-writes typed-kept boundary
)

# The app must serve its own bundle. Pointing it at a dev server made it depend on `npm run
# dev` being up and healthy, which produced both a connection error and a blank window.
step "app is standalone" bash -c '! grep -q devUrl src-tauri/tauri.conf.json'

# Only what is meant to be public is tracked (.github/published-paths says what that is).
step "nothing stray is published" bash -c '! git ls-files | grep -vxE -f <(grep -vE "^(#|$)" .github/published-paths)'
# Every workflow's expressions and inputs are what GitHub will accept (actionlint).
step "workflows lint" actionlint -shellcheck=
# The Flatpak builds offline: every package the lockfiles name must be in its sources.
step "flatpak sources current" python3 packaging/flatpak/sources-current.py
# The open-source licences the app shows (src/licences.json) are the ones the lockfiles give now.
# Writing them needs cargo-about; without it this says so and passes, and the release checks.
licences_current() {
  if ! cargo about --version >/dev/null 2>&1; then
    echo "cargo-about is not installed, so the licence list was not checked (cargo install --locked cargo-about@0.9.3)"
    return 0
  fi
  npm run --silent licences && git diff --exit-code --stat src/licences.json \
    || { echo "src/licences.json is out of date: run npm run licences and commit"; return 1; }
}
step "licence list current" licences_current


# Every suite CI runs is one this gate runs too, so a suite renamed or removed here can't
# leave CI asking for it, and nothing CI checks goes unchecked here.
ci_suites() {
  local t missing=0
  for t in $(sed -n '/suites="/,/"/p' .github/workflows/ci.yml | tr -d '"' | sed 's/.*suites=//'); do
    [[ " ${SUITES[*]} " == *" $t "* ]] || { echo "CI runs $t, which this gate does not"; missing=1; }
  done
  return $missing
}
step "CI's suites are the gate's" ci_suites

# The app embeds the built bundle when it compiles, so the bundle is built before the Rust lane
# starts and never changes under it. Built once per run and served once below; the type check is
# its own step (typescript), so a shard of the gate doesn't type-check again just to build.
step "frontend build"   npx vite build

# The Rust lane runs behind everything else; its output is kept and shown at the end.
rust_lane() {
  step "rust format"      cargo fmt --all -- --check
  step "rust lint"        cargo clippy --workspace --all-targets -- -D warnings
  # The keyring code against a real gnome-keyring: a throwaway one, on a private session bus with
  # its own folders, never the person's own (session.rs, secret_service_tests).
  real_keyring() {
    local t; t=$(mktemp -d) && mkdir -p "$t/data" "$t/run" && chmod 700 "$t/run"
    XDG_DATA_HOME="$t/data" XDG_RUNTIME_DIR="$t/run" dbus-run-session -- bash -c '
      echo -n throwaway | gnome-keyring-daemon --unlock --components=secrets >/dev/null 2>&1
      export QUINCE_ISOLATED_KEYRING=$DBUS_SESSION_BUS_ADDRESS
      cargo test -q -p quince-auth --lib secret_service -- --ignored'
    local rc=$?; rm -rf "$t"; return $rc
  }
  if command -v gnome-keyring-daemon >/dev/null && command -v dbus-run-session >/dev/null; then
    step "real keyring"   real_keyring
  fi
  # nextest, as CI runs it (.config/nextest.toml): every core, hung tests stopped, slow ones named.
  step "rust tests"       cargo nextest run --workspace --lib --bins --tests --profile ci --hide-progress-bar
  # Windows-only code compiles here too, so a change to shared code cannot break the Windows
  # build unseen (cfg(windows) files are never compiled for Linux).
  step "windows compiles" cargo check --workspace --tests --target x86_64-pc-windows-gnu
  return "$fail"
}
rust_pid=""
if [ "$SHARD_K" = 0 ]; then rust_lane >"$out/rust.log" 2>&1 & rust_pid=$!; fi

step "typescript"       npx tsc --noEmit
# Every model test, the way CI's "Model tests" runs them.
step "model tests"      bash -c 'node --test .uiverify/*.test.mjs'

# The browser checks need the built bundle served.
npx vite preview --port 4173 --strictPort >/tmp/quince-preview.log 2>&1 &
preview=$!
trap 'kill $preview 2>/dev/null' EXIT
for _ in $(seq 20); do curl -sf -o /dev/null http://localhost:4173/ && break; sleep 0.5; done

export PLAYWRIGHT_SKIP_VALIDATE_HOST_REQUIREMENTS=1
# Playwright's WebKit on this Arch machine needs the shim; a runner given Playwright's own system
# dependencies (playwright install --with-deps, gate.yml) does not.
[ -n "${GATE_SYSTEM_DEPS:-}" ] || step "webkit: set up"   .uiverify/webkit-libs.sh

# One Chromium and one WebKit for the whole run, each suite connecting to its engine's
# (browsers.mjs): a launch per suite was a browser started and stopped 120 times.
# Not on the gate's shard 0, which runs no suite and has no browser installed. Should they not
# start, each suite launches its own, as before.
ws=$(mktemp) browsers=""
if [ "$SHARD_N" = 1 ] || [ "$SHARD_K" != 0 ]; then
  node .uiverify/browsers.mjs "$ws" &
  browsers=$!
  trap 'kill $preview $browsers 2>/dev/null; rm -f "$ws"' EXIT
  for _ in $(seq 120); do [ -s "$ws" ] && break; sleep 0.25; done
  # shellcheck disable=SC1090
  [ -s "$ws" ] && . "$ws"
fi
for t in "${SUITES[@]}"; do
  pooled "$t" node ".uiverify/$t.mjs"
  pooled "webkit: $t" env ENGINE=webkit node ".uiverify/$t.mjs"
done

# Not a bare `wait` when this shard ran none: that waits for the preview server, for ever.
[ "${#pids[@]}" -eq 0 ] || wait "${pids[@]}" 2>/dev/null
for i in "${!names[@]}"; do
  printf '\n\033[1m── %s ──\033[0m\n' "${names[$i]}"
  if [ "$(cat "$out/$i.rc" 2>/dev/null)" = 0 ]; then printf '\033[32mok\033[0m\n'
  elif [ -n "${GATE_SHARD:-}" ]; then
    cat "$out/$i.log"; printf '\033[33mfailed in the pool: run again alone at the end\033[0m\n'
    again+=("$i")
  else cat "$out/$i.log"; printf '\033[31mFAILED\033[0m\n'; fail=1; fi
done
# The Rust lane, waited for and shown.
if [ -n "$rust_pid" ]; then
  wait "$rust_pid"; rust_rc=$?
  cat "$out/rust.log"; [ "$rust_rc" -eq 0 ] || fail=1
fi
# On GitHub's runners (two browsers to four cores, no GPU, WebKit drawing in software) a suite
# now and then fails in the pool, starved, that never fails alone: each failed one runs again
# alone here. Failing again fails the gate; passing, it is named in the run's annotations, so a
# suite that only passes alone is seen and fixed, never silently absorbed.
for i in "${again[@]}"; do
  printf '\n\033[1m── %s (again, alone) ──\033[0m\n' "${names[$i]}"
  if eval "${cmds[$i]}"; then
    printf '\033[32mok\033[0m\n'
    printf '::warning title=Passed only alone::%s failed in the pool and passed alone\n' "${names[$i]}"
  else printf '\033[31mFAILED\033[0m\n'; fail=1; fi
done
rm -rf "$out"

printf '\n'
if [ "$fail" -eq 0 ]; then printf '\033[32mAll checks passed.\033[0m\n'; else printf '\033[31mSome checks failed.\033[0m\n'; fi
exit "$fail"
