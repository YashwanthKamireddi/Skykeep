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
    "warm the browsers") [ "$SHARD_N" = 1 ] || [ "$SHARD_K" != 0 ] || return 0 ;;
    *) [ "$SHARD_K" = 0 ] || return 0 ;;
  esac
  run_step "$@"
}
# A step whatever the shard: a timed suite this shard took.
run_step() {
  printf '\n\033[1m── %s ──\033[0m\n' "$1"; shift
  if "$@"; then printf '\033[32mok\033[0m\n'; else printf '\033[31mFAILED\033[0m\n'; fail=1; fi
}

# The machine has many cores and these checks are independent of one another, so they run side by
# side: the Rust lane beside the web lane, and the browser checks in a pool. Run one by one they
# took about forty minutes at a load of 1.5 on twelve cores. Each browser is several processes, so
# the pool is half the cores; CHECK_JOBS changes it. Checks that measure time run alone at the
# end, where a busy machine can't make them fail (run six at a time, the scroll and paging
# checks measured frames of 450–1000 ms that alone are 17–575 ms). Results print in this file's order.
JOBS=${CHECK_JOBS:-$(( $(nproc) / 2 ))}; [ "$JOBS" -ge 1 ] || JOBS=1
out=$(mktemp -d)
names=() cmds=() pids=() later=() again=()
# Also alone: photos-strip opens a 2,000-photo library (under six browsers its window took past
# 30 s to appear), and contacts-lists times "at once" in both modes (9 and 10 Nov, each failed
# only in the pool and passed 3 of 3 alone). The same for the checks with a clock in them: a
# step or a write "at once" in so many milliseconds (calendar-optimistic, contacts-keys,
# drive-select, drive-paste, list-walk, reminders-perf), a frame-by-frame capture (photos-close,
# photos-viewer-frames, photos-slideshow, photos-loading) and a take-over inside a 450 ms glide
# (photos-glide-takeover). calendar-optimistic and contacts-keys failed in a pool of three at a
# load of 20 and passed alone (11 Dec). settings-connections-approval checks that a press in a
# card's first 500 ms is not taken: a slow round trip in a busy pool would outlast that moment.
timed() { case "$*" in *notes-long.mjs*|*photos-scale.mjs*|*photos-scroll.mjs*|*photos-paging.mjs*|*photos-dense-months.mjs*|*photos-levels-scale.mjs*|*photos-strip.mjs*|*contacts-lists.mjs*|*glass-frames.mjs*|*long-lists.mjs*|*photos-month-middle.mjs*|*calendar-optimistic.mjs*|*contacts-keys.mjs*|*drive-select.mjs*|*drive-paste.mjs*|*list-walk.mjs*|*reminders-perf.mjs*|*photos-close.mjs*|*photos-viewer-frames.mjs*|*photos-slideshow.mjs*|*photos-glide-takeover.mjs*|*photos-loading.mjs*|*reminders-tick.mjs*|*photos-open-on-newest.mjs*|*glass-motion.mjs*|*settings-connections-approval.mjs*) return 0 ;; esac; return 1; }
pooled() {
  local name=$1; shift
  seen=$((seen + 1))
  if [ "$SHARD_N" -gt 1 ]; then [ $(( (seen - 1) % (SHARD_N - 1) + 1 )) -eq "$SHARD_K" ] || return 0; fi
  if timed "$@"; then later+=("$name"$'\x1f'"$(printf '%q ' "$@")"); return; fi
  local i=${#names[@]}; names+=("$name"); cmds+=("$(printf '%q ' "$@")")
  while :; do
    local live=0 p; for p in "${pids[@]}"; do kill -0 "$p" 2>/dev/null && live=$((live + 1)); done
    [ "$live" -lt "$JOBS" ] && break; wait -n "${pids[@]}" 2>/dev/null
  done
  ( "$@" >"$out/$i.log" 2>&1; echo $? >"$out/$i.rc" ) &
  pids+=($!)
}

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
    grep -q "\.uiverify/$t\.mjs" scripts/check.sh || { echo "CI runs $t, which this gate does not"; missing=1; }
  done
  return $missing
}
step "CI's suites are the gate's" ci_suites

# The app embeds the built bundle when it compiles, so the bundle is built before the Rust lane
# starts and never changes under it.
step "frontend build"   npm run build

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
step "calendar layout"  node --test .uiverify/calendar-model.test.mjs
step "notes layout"     node --test .uiverify/notes-model.test.mjs
step "notes editor model" node --test .uiverify/notes-rich.test.mjs
# Every model test, the way CI's "Model tests" runs them, so a test file this list doesn't name
# can't pass here and fail there.
step "model tests (all)" bash -c 'node --test .uiverify/*.test.mjs'

# The browser checks need the built bundle served.
npx vite preview --port 4173 --strictPort >/tmp/quince-preview.log 2>&1 &
preview=$!
trap 'kill $preview 2>/dev/null' EXIT
for _ in $(seq 20); do curl -sf -o /dev/null http://localhost:4173/ && break; sleep 0.5; done

export PLAYWRIGHT_SKIP_VALIDATE_HOST_REQUIREMENTS=1
# Playwright's WebKit on this Arch machine needs the shim; a runner given Playwright's own system
# dependencies (playwright install --with-deps, gate.yml) does not.
[ -n "${GATE_SYSTEM_DEPS:-}" ] || step "webkit: set up"   .uiverify/webkit-libs.sh

pooled "content policy"   node .uiverify/csp.mjs
pooled "sign out"         node .uiverify/signout.mjs
pooled "calendar edits"   node .uiverify/calendar-edits.mjs
pooled "sidebar button"   node .uiverify/side-pane.mjs
pooled "popover on screen" node .uiverify/calendar-popover-fit.mjs
pooled "shortcuts fit"    node .uiverify/shortcuts-fit.mjs
pooled "webkit: shortcuts fit" env ENGINE=webkit node .uiverify/shortcuts-fit.mjs
pooled "notes add link"     node .uiverify/notes-add-link.mjs
pooled "notes heading fold" node .uiverify/notes-heading-fold.mjs
pooled "webkit: notes heading fold" env ENGINE=webkit node .uiverify/notes-heading-fold.mjs
pooled "notes list width" node .uiverify/notes-list-width.mjs
pooled "webkit: notes list width" env ENGINE=webkit node .uiverify/notes-list-width.mjs
pooled "notes link menu" node .uiverify/notes-link-menu.mjs
pooled "webkit: notes link menu" env ENGINE=webkit node .uiverify/notes-link-menu.mjs
pooled "notes own window" node .uiverify/notes-own-window.mjs
pooled "webkit: notes own window" env ENGINE=webkit node .uiverify/notes-own-window.mjs
pooled "launcher status"    node .uiverify/launcher-status.mjs
pooled "webkit: launcher status" env ENGINE=webkit node .uiverify/launcher-status.mjs
pooled "german"             node .uiverify/german.mjs
pooled "webkit: german"     env ENGINE=webkit node .uiverify/german.mjs
pooled "german labels"      node .uiverify/german-labels.mjs
pooled "webkit: german labels" env ENGINE=webkit node .uiverify/german-labels.mjs
pooled "german questions"   node .uiverify/german-confirms.mjs
pooled "webkit: german questions" env ENGINE=webkit node .uiverify/german-confirms.mjs
pooled "webkit: notes add link" env ENGINE=webkit node .uiverify/notes-add-link.mjs
pooled "updates"          node .uiverify/updates.mjs
pooled "licences"         node .uiverify/licences.mjs
pooled "webkit: licences" env ENGINE=webkit node .uiverify/licences.mjs
pooled "ui renders"       node .uiverify/shots.mjs
pooled "nav behaviour"    node .uiverify/assert.mjs
pooled "accessibility"    node .uiverify/a11y.mjs
pooled "keyboard only"    node .uiverify/keyboard.mjs
pooled "somewhere else"   node .uiverify/elsewhere.mjs
pooled "writing a note"   node .uiverify/notes-compose.mjs
pooled "notes saved on quit" node .uiverify/notes-flush.mjs
pooled "webkit: notes saved on quit" env ENGINE=webkit node .uiverify/notes-flush.mjs
pooled "photos screen quiet" node .uiverify/photos-screen-quiet.mjs
pooled "webkit: photos screen quiet" env ENGINE=webkit node .uiverify/photos-screen-quiet.mjs
pooled "deleting a note"  node .uiverify/notes-trash.mjs
pooled "pinning a note"   node .uiverify/notes-pin.mjs
pooled "a long note"      node .uiverify/notes-long.mjs
pooled "uploading"        node .uiverify/drive-upload.mjs
pooled "calendar grids"   node .uiverify/calendar.mjs
pooled "calendar accounts" node .uiverify/calendar-accounts.mjs
pooled "every size"       node .uiverify/sizes.mjs
pooled "narrow windows"   node .uiverify/compact.mjs
pooled "a screen failing"  node .uiverify/boundary.mjs
pooled "coming back"       node .uiverify/resume.mjs
pooled "birthdays, holidays" node .uiverify/occasions.mjs
pooled "drive folders"    node .uiverify/drive-nav.mjs
pooled "birthdays in contacts" node .uiverify/contact-birthday.mjs
pooled "contact labels"    node .uiverify/contacts-labels.mjs
pooled "calendar go to date" node .uiverify/calendar-goto.mjs
pooled "calendar calendars" node .uiverify/calendar-collections.mjs
pooled "calendar right-click" node .uiverify/calendar-rightclick.mjs
pooled "calendar zones"    node .uiverify/calendar-zone.mjs
pooled "drive names"       node .uiverify/drive-names.mjs
pooled "notes autoformat"  node .uiverify/notes-autoformat.mjs
pooled "reminder ticks"    node .uiverify/reminders-tick.mjs
pooled "waiting to sync"   node .uiverify/outbox-pending.mjs
pooled "photos"            node .uiverify/photos.mjs
pooled "photos preparing"  node .uiverify/photos-preparing.mjs
pooled "photo albums"      node .uiverify/photos-albums.mjs
pooled "photos at scale"   node .uiverify/photos-scale.mjs
pooled "photos memory"     node .uiverify/photos-memory.mjs
pooled "webkit: photos memory" env ENGINE=webkit node .uiverify/photos-memory.mjs
pooled "photos scrolling"  node .uiverify/photos-scroll.mjs
pooled "webkit: photos scrolling" env ENGINE=webkit node .uiverify/photos-scroll.mjs
pooled "photos paging"     node .uiverify/photos-paging.mjs
pooled "photos open on newest" node .uiverify/photos-open-on-newest.mjs
pooled "webkit: photos open on newest" env ENGINE=webkit node .uiverify/photos-open-on-newest.mjs
pooled "photos sort hints" node .uiverify/photos-sort-hints.mjs
pooled "photos sweep whole" node .uiverify/photos-sweep-whole.mjs
pooled "webkit: photos sweep whole" env ENGINE=webkit node .uiverify/photos-sweep-whole.mjs
pooled "photos sweep keys" node .uiverify/photos-sweep-keys.mjs
pooled "webkit: photos sweep keys" env ENGINE=webkit node .uiverify/photos-sweep-keys.mjs
pooled "open items"        node .uiverify/open-items.mjs
pooled "webkit: open items" env ENGINE=webkit node .uiverify/open-items.mjs
pooled "webkit: photos sort hints" env ENGINE=webkit node .uiverify/photos-sort-hints.mjs
pooled "photos dense months" node .uiverify/photos-dense-months.mjs
pooled "webkit: dense months" env ENGINE=webkit node .uiverify/photos-dense-months.mjs
pooled "photos levels"     env ENGINE=webkit node .uiverify/photos-levels-scale.mjs
pooled "photos years, months" node .uiverify/photos-levels.mjs
pooled "webkit: years, months" env ENGINE=webkit node .uiverify/photos-levels.mjs
pooled "photos drag"       node .uiverify/photos-drag.mjs
pooled "drag pictures"     node .uiverify/drag-picture.mjs
pooled "photos keys"       node .uiverify/photos-keys.mjs
pooled "photos sort"       node .uiverify/photos-sort.mjs
pooled "slideshow"         node .uiverify/photos-show.mjs
pooled "photo captions"    node .uiverify/photos-caption.mjs
pooled "photos real faults" node .uiverify/photos-real.mjs
pooled "photos media types" node .uiverify/photos-media-types.mjs
pooled "webkit: photos media types" env ENGINE=webkit node .uiverify/photos-media-types.mjs
pooled "whole photos"      node .uiverify/photos-fit.mjs
pooled "star ratings"      node .uiverify/photos-rating.mjs
pooled "viewer, real sizes" node .uiverify/photos-viewer-real.mjs
pooled "filmstrip"         node .uiverify/photos-strip.mjs
pooled "place & keywords"  node .uiverify/photos-info.mjs
pooled "download options"  node .uiverify/photos-download.mjs
pooled "adjust date"       node .uiverify/photos-date.mjs
pooled "photo search"      node .uiverify/photos-search.mjs
pooled "full quality"      node .uiverify/photos-quality.mjs
pooled "library switcher"  node .uiverify/photos-library-switcher.mjs
pooled "notes delete"      node .uiverify/notes-delete.mjs
pooled "notes no text"     node .uiverify/notes-no-text.mjs
pooled "empty today"     node .uiverify/reminders-empty.mjs
pooled "calendar keys"   node .uiverify/calendar-keys.mjs
pooled "reminders instant" node .uiverify/reminders-instant.mjs
pooled "app window quiet" node .uiverify/app-window-quiet.mjs
pooled "webkit: app window quiet" env ENGINE=webkit node .uiverify/app-window-quiet.mjs
pooled "reminders current" node .uiverify/reminders-current.mjs
pooled "webkit: reminders current" env ENGINE=webkit node .uiverify/reminders-current.mjs
pooled "calendar instant"  node .uiverify/calendar-instant.mjs
pooled "notes instant"     node .uiverify/notes-instant.mjs
pooled "drive sort"        node .uiverify/drive-sort.mjs
pooled "drive trash"       node .uiverify/drive-trash.mjs
pooled "drive info"        node .uiverify/drive-info.mjs
pooled "drive busy quiet"  node .uiverify/drive-busy-quiet.mjs
pooled "drive delete"      node .uiverify/drive-delete.mjs
pooled "drive delete changed" node .uiverify/drive-delete-changed.mjs
pooled "notes folders"     node .uiverify/notes-folders.mjs
pooled "list info"         node .uiverify/reminders-list-info.mjs
pooled "list icon picker"  node .uiverify/reminders-list-icon-pick.mjs
pooled "webkit: list icon picker" env ENGINE=webkit node .uiverify/reminders-list-icon-pick.mjs
pooled "reminder date"     node .uiverify/reminders-date.mjs
pooled "reminder keys"     node .uiverify/reminders-keys.mjs
pooled "reminder section folds" node .uiverify/reminders-section-fold.mjs
pooled "webkit: reminder section folds" env ENGINE=webkit node .uiverify/reminders-section-fold.mjs
pooled "reminder section add" node .uiverify/reminders-section-add.mjs
pooled "webkit: reminder section add" env ENGINE=webkit node .uiverify/reminders-section-add.mjs
pooled "reminder detail title" node .uiverify/reminders-detail-title.mjs
pooled "webkit: reminder detail title" env ENGINE=webkit node .uiverify/reminders-detail-title.mjs
pooled "reminder sections" node .uiverify/reminders-sections.mjs
pooled "webkit: reminder sections" env ENGINE=webkit node .uiverify/reminders-sections.mjs
pooled "tag suggestions"   node .uiverify/reminders-tag-suggest.mjs
pooled "reminder details dismiss" node .uiverify/reminders-detail-dismiss.mjs
pooled "webkit: reminder details dismiss" env ENGINE=webkit node .uiverify/reminders-detail-dismiss.mjs
pooled "done suggestions" node .uiverify/reminders-suggest-done.mjs
pooled "webkit: done suggestions" env ENGINE=webkit node .uiverify/reminders-suggest-done.mjs
pooled "contacts order"    node .uiverify/contacts-order.mjs
pooled "contacts CJK names" node .uiverify/contacts-cjk-names.mjs
pooled "contacts lists"    node .uiverify/contacts-lists.mjs
# A frame's budget is this machine's; GitHub's runner is about 1.7 times slower (Contacts' 50,000
# cards opened in a 151 ms frame here, 251 ms there), so the gate sets its own (gate.yml).
pooled "long lists"        env BUDGET="${LONG_LISTS_BUDGET:-250}" node .uiverify/long-lists.mjs
pooled "webkit: long lists" env ENGINE=webkit BUDGET="${LONG_LISTS_BUDGET:-250}" node .uiverify/long-lists.mjs
pooled "drive keys"        node .uiverify/drive-keys.mjs
pooled "drive drag"        node .uiverify/drive-drag.mjs
pooled "drive recents"     node .uiverify/drive-recents.mjs
pooled "drive gone folder" node .uiverify/drive-gone.mjs
pooled "drive move back"   node .uiverify/drive-move-back.mjs
pooled "settings"          node .uiverify/settings.mjs
pooled "calendar day steps" node .uiverify/calendar-daystep.mjs
pooled "calendar day key"   node .uiverify/calendar-day-key.mjs
pooled "webkit: calendar day key" env ENGINE=webkit node .uiverify/calendar-day-key.mjs
pooled "pending writes"    node .uiverify/pending-writes.mjs
pooled "row hover"         node .uiverify/row-hover.mjs
pooled "reminders switch"  node .uiverify/reminders-switch.mjs
pooled "upload cancel"     node .uiverify/drive-upload-cancel.mjs
pooled "folder download"   node .uiverify/drive-download.mjs
pooled "note row pictures" node .uiverify/notes-list-pictures.mjs
pooled "webkit: note row pictures" env ENGINE=webkit node .uiverify/notes-list-pictures.mjs
pooled "contacts by card"  node .uiverify/contacts-items.mjs
pooled "drive widths"      node .uiverify/drive-widths.mjs
pooled "glass rules"       node .uiverify/glass-motion.mjs
pooled "webkit: glass rules" env ENGINE=webkit node .uiverify/glass-motion.mjs
pooled "glass frames"      node .uiverify/glass-frames.mjs
pooled "webkit: glass frames" env ENGINE=webkit node .uiverify/glass-frames.mjs
pooled "open at login"     node .uiverify/login-item.mjs
pooled "update this app"   node .uiverify/footer-refresh.mjs
pooled "webkit: update this app" env ENGINE=webkit node .uiverify/footer-refresh.mjs
pooled "quiet pass, no redraw" node .uiverify/sync-store.mjs
pooled "webkit: quiet pass, no redraw" env ENGINE=webkit node .uiverify/sync-store.mjs
pooled "notes tables"      node .uiverify/notes-table.mjs
pooled "reminder menu"     node .uiverify/reminders-context.mjs
pooled "notes media"       node .uiverify/notes-media.mjs
pooled "notes divider"     node .uiverify/notes-divider.mjs
pooled "webkit: notes divider" env ENGINE=webkit node .uiverify/notes-divider.mjs
pooled "webkit: tables"    env ENGINE=webkit node .uiverify/notes-table.mjs
pooled "webkit: labels"    env ENGINE=webkit node .uiverify/contacts-labels.mjs
pooled "webkit: go to date" env ENGINE=webkit node .uiverify/calendar-goto.mjs
pooled "webkit: calendars"  env ENGINE=webkit node .uiverify/calendar-collections.mjs
pooled "webkit: calendar right-click" env ENGINE=webkit node .uiverify/calendar-rightclick.mjs
pooled "webkit: drive names" env ENGINE=webkit node .uiverify/drive-names.mjs
pooled "webkit: autoformat" env ENGINE=webkit node .uiverify/notes-autoformat.mjs
pooled "webkit: ticks"     env ENGINE=webkit node .uiverify/reminders-tick.mjs
pooled "webkit: unsent"    env ENGINE=webkit node .uiverify/outbox-pending.mjs
pooled "webkit: photos"    env ENGINE=webkit node .uiverify/photos.mjs
pooled "app windows"       node .uiverify/app-window.mjs
pooled "webkit: app windows" env ENGINE=webkit node .uiverify/app-window.mjs
pooled "old storage"       node .uiverify/old-storage.mjs
pooled "webkit: old storage" env ENGINE=webkit node .uiverify/old-storage.mjs
pooled "new event"         node .uiverify/calendar-new-event.mjs
pooled "webkit: new event" env ENGINE=webkit node .uiverify/calendar-new-event.mjs
pooled "notes attach"      node .uiverify/notes-attach-feedback.mjs
pooled "webkit: notes attach" env ENGINE=webkit node .uiverify/notes-attach-feedback.mjs
pooled "webkit: albums"    env ENGINE=webkit node .uiverify/photos-albums.mjs
pooled "webkit: at scale"  env ENGINE=webkit node .uiverify/photos-scale.mjs
pooled "photos: into a long month"  node .uiverify/photos-month-middle.mjs
pooled "webkit: into a long month"  env ENGINE=webkit node .uiverify/photos-month-middle.mjs
pooled "webkit: drag"      env ENGINE=webkit node .uiverify/photos-drag.mjs
pooled "webkit: drag pictures" env ENGINE=webkit node .uiverify/drag-picture.mjs
# As Skykeep's window is on Windows, where no drag event of the engine's reaches the page.
pooled "windows: photos drag"    env WEBVIEW2=1 node .uiverify/photos-drag.mjs
pooled "windows: reminder drag"  env WEBVIEW2=1 node .uiverify/reminders-drag-list.mjs
pooled "windows: contacts drag"  env WEBVIEW2=1 node .uiverify/contacts-lists.mjs
pooled "webkit: keys"      env ENGINE=webkit node .uiverify/photos-keys.mjs
pooled "webkit: sort"      env ENGINE=webkit node .uiverify/photos-sort.mjs
pooled "webkit: slideshow" env ENGINE=webkit node .uiverify/photos-show.mjs
pooled "webkit: captions"  env ENGINE=webkit node .uiverify/photos-caption.mjs
pooled "webkit: real faults" env ENGINE=webkit node .uiverify/photos-real.mjs
pooled "webkit: whole photos" env ENGINE=webkit node .uiverify/photos-fit.mjs
pooled "webkit: ratings"   env ENGINE=webkit node .uiverify/photos-rating.mjs
pooled "webkit: viewer sizes" env ENGINE=webkit node .uiverify/photos-viewer-real.mjs
pooled "webkit: filmstrip" env ENGINE=webkit node .uiverify/photos-strip.mjs
pooled "webkit: place & keywords" env ENGINE=webkit node .uiverify/photos-info.mjs
pooled "webkit: downloads" env ENGINE=webkit node .uiverify/photos-download.mjs
pooled "webkit: adjust date" env ENGINE=webkit node .uiverify/photos-date.mjs
pooled "webkit: search"    env ENGINE=webkit node .uiverify/photos-search.mjs
pooled "webkit: full quality" env ENGINE=webkit node .uiverify/photos-quality.mjs
pooled "webkit: delete"    env ENGINE=webkit node .uiverify/notes-delete.mjs
pooled "webkit: row hover" env ENGINE=webkit node .uiverify/row-hover.mjs
pooled "reminder colours"  node .uiverify/calendar-reminder-colour.mjs
pooled "calendar dblclick"  node .uiverify/calendar-dblclick.mjs
pooled "menus"             node .uiverify/menus.mjs
pooled "webkit: menus"     env ENGINE=webkit node .uiverify/menus.mjs
pooled "contacts vcard"    node .uiverify/contacts-vcard.mjs
pooled "contacts select"   node .uiverify/contacts-select.mjs
pooled "contacts search"   node .uiverify/contacts-search.mjs
pooled "webkit: contacts search" env ENGINE=webkit node .uiverify/contacts-search.mjs
pooled "contacts instant"  node .uiverify/contacts-instant.mjs
pooled "contacts merge selected" node .uiverify/contacts-merge-selected.mjs
pooled "webkit: contacts merge selected" env ENGINE=webkit node .uiverify/contacts-merge-selected.mjs
pooled "calendar alerts"   node .uiverify/calendar-alerts.mjs
pooled "calendar repeat"   node .uiverify/calendar-repeat.mjs
pooled "reminder add/done"  node .uiverify/reminders-add-done.mjs
pooled "notes formatted"   node .uiverify/notes-formatted.mjs
pooled "notes merge"       node .uiverify/notes-merge.mjs

# The same screens in WebKit, the engine Quince draws in. Chromium above catches most things;
# this catches what only WebKit does — pointer capture, blur on removal, its own layout.
pooled "webkit: nav"      env ENGINE=webkit node .uiverify/assert.mjs
pooled "webkit: keyboard" env ENGINE=webkit node .uiverify/keyboard.mjs
pooled "webkit: notes"    bash -c 'ENGINE=webkit node .uiverify/notes-compose.mjs && ENGINE=webkit node .uiverify/notes-trash.mjs && ENGINE=webkit node .uiverify/notes-pin.mjs && ENGINE=webkit node .uiverify/notes-long.mjs'
pooled "webkit: drive"    env ENGINE=webkit node .uiverify/drive-upload.mjs
pooled "webkit: calendar" env ENGINE=webkit node .uiverify/calendar.mjs
pooled "webkit: sizes"    env ENGINE=webkit node .uiverify/sizes.mjs
pooled "webkit: narrow"   env ENGINE=webkit node .uiverify/compact.mjs
pooled "webkit: failing"  env ENGINE=webkit node .uiverify/boundary.mjs
pooled "webkit: back"     env ENGINE=webkit node .uiverify/resume.mjs
pooled "webkit: occasions" env ENGINE=webkit node .uiverify/occasions.mjs
pooled "webkit: drive nav" env ENGINE=webkit node .uiverify/drive-nav.mjs
pooled "webkit: download" env ENGINE=webkit node .uiverify/drive-download.mjs
pooled "sign-in keyring"  node .uiverify/signin-keyring.mjs
pooled "lapse reason"     node .uiverify/lapse-reason.mjs
pooled "device approval"  node .uiverify/device-approval.mjs
pooled "code only when asked" node .uiverify/code-lapse.mjs
pooled "new iCloud terms"  node .uiverify/icloud-terms.mjs
pooled "security keys"     node .uiverify/security-key.mjs
pooled "webkit: approval" env ENGINE=webkit node .uiverify/device-approval.mjs
pooled "calendar undo"    node .uiverify/calendar-undo.mjs
pooled "undo delete"      node .uiverify/undo-delete.mjs
pooled "webkit: undo delete" env ENGINE=webkit node .uiverify/undo-delete.mjs
pooled "backup"           node .uiverify/settings-backup.mjs
pooled "report a problem" node .uiverify/report-problem.mjs
pooled "webkit: report a problem" env ENGINE=webkit node .uiverify/report-problem.mjs
pooled "webkit: backup"   env ENGINE=webkit node .uiverify/settings-backup.mjs
pooled "downloaded"       node .uiverify/settings-downloaded.mjs
pooled "small fixes"      node .uiverify/ui-small-bugs.mjs
pooled "webkit: small fixes" env ENGINE=webkit node .uiverify/ui-small-bugs.mjs
pooled "webkit: downloaded" env ENGINE=webkit node .uiverify/settings-downloaded.mjs

# The whole app around the screens: keys that work anywhere, menus, sheets, appearance and themes,
# search from Home, what a sync landing does, and the words in every language.
pooled "a11y keys" node .uiverify/a11y-keys.mjs
pooled "webkit: a11y keys" env ENGINE=webkit node .uiverify/a11y-keys.mjs
pooled "appearance accent" node .uiverify/appearance-accent.mjs
pooled "webkit: appearance accent" env ENGINE=webkit node .uiverify/appearance-accent.mjs
pooled "appearance switch" node .uiverify/appearance-switch.mjs
pooled "webkit: appearance switch" env ENGINE=webkit node .uiverify/appearance-switch.mjs
pooled "app keys" node .uiverify/app-keys.mjs
pooled "webkit: app keys" env ENGINE=webkit node .uiverify/app-keys.mjs
pooled "app keys modal" node .uiverify/app-keys-modal.mjs
pooled "webkit: app keys modal" env ENGINE=webkit node .uiverify/app-keys-modal.mjs
pooled "design language" node .uiverify/design-language.mjs
pooled "webkit: design language" env ENGINE=webkit node .uiverify/design-language.mjs
pooled "float on top" node .uiverify/float-on-top.mjs
pooled "webkit: float on top" env ENGINE=webkit node .uiverify/float-on-top.mjs
pooled "frost surfaces" node .uiverify/frost-surfaces.mjs
pooled "webkit: frost surfaces" env ENGINE=webkit node .uiverify/frost-surfaces.mjs
pooled "home search" node .uiverify/home-search.mjs
pooled "webkit: home search" env ENGINE=webkit node .uiverify/home-search.mjs
pooled "intake" node .uiverify/intake.mjs
pooled "webkit: intake" env ENGINE=webkit node .uiverify/intake.mjs
pooled "keyring notice" node .uiverify/keyring-notice.mjs
pooled "webkit: keyring notice" env ENGINE=webkit node .uiverify/keyring-notice.mjs
pooled "list arrival" node .uiverify/list-arrival.mjs
pooled "webkit: list arrival" env ENGINE=webkit node .uiverify/list-arrival.mjs
pooled "list walk" node .uiverify/list-walk.mjs
pooled "webkit: list walk" env ENGINE=webkit node .uiverify/list-walk.mjs
pooled "menu aim" node .uiverify/menu-aim.mjs
pooled "webkit: menu aim" env ENGINE=webkit node .uiverify/menu-aim.mjs
pooled "menu keys" node .uiverify/menu-keys.mjs
pooled "webkit: menu keys" env ENGINE=webkit node .uiverify/menu-keys.mjs
pooled "reveal addressed" node .uiverify/reveal-addressed.mjs
pooled "webkit: reveal addressed" env ENGINE=webkit node .uiverify/reveal-addressed.mjs
pooled "sheet focus" node .uiverify/sheet-focus.mjs
pooled "webkit: sheet focus" env ENGINE=webkit node .uiverify/sheet-focus.mjs
pooled "shell quiet" node .uiverify/shell-quiet.mjs
pooled "webkit: shell quiet" env ENGINE=webkit node .uiverify/shell-quiet.mjs
pooled "signin code route" node .uiverify/signin-code-route.mjs
pooled "webkit: signin code route" env ENGINE=webkit node .uiverify/signin-code-route.mjs
pooled "sync quiet" node .uiverify/sync-quiet.mjs
pooled "webkit: sync quiet" env ENGINE=webkit node .uiverify/sync-quiet.mjs
pooled "theme design" node .uiverify/theme-design.mjs
pooled "webkit: theme design" env ENGINE=webkit node .uiverify/theme-design.mjs
pooled "theme files" node .uiverify/theme-files.mjs
pooled "webkit: theme files" env ENGINE=webkit node .uiverify/theme-files.mjs
pooled "time format" node .uiverify/time-format.mjs
pooled "webkit: time format" env ENGINE=webkit node .uiverify/time-format.mjs
pooled "translated rows" node .uiverify/translated-rows.mjs
pooled "webkit: translated rows" env ENGINE=webkit node .uiverify/translated-rows.mjs
pooled "zoom" node .uiverify/zoom.mjs
pooled "webkit: zoom" env ENGINE=webkit node .uiverify/zoom.mjs
# Calendar.
pooled "calendar allday drag" node .uiverify/calendar-allday-drag.mjs
pooled "webkit: calendar allday drag" env ENGINE=webkit node .uiverify/calendar-allday-drag.mjs
pooled "calendar allday reminders" node .uiverify/calendar-allday-reminders.mjs
pooled "webkit: calendar allday reminders" env ENGINE=webkit node .uiverify/calendar-allday-reminders.mjs
pooled "calendar audit" node .uiverify/calendar-audit.mjs
pooled "webkit: calendar audit" env ENGINE=webkit node .uiverify/calendar-audit.mjs
pooled "calendar custom repeat" node .uiverify/calendar-custom-repeat.mjs
pooled "webkit: calendar custom repeat" env ENGINE=webkit node .uiverify/calendar-custom-repeat.mjs
pooled "calendar default" node .uiverify/calendar-default.mjs
pooled "webkit: calendar default" env ENGINE=webkit node .uiverify/calendar-default.mjs
pooled "calendar dragscroll" node .uiverify/calendar-dragscroll.mjs
pooled "webkit: calendar dragscroll" env ENGINE=webkit node .uiverify/calendar-dragscroll.mjs
pooled "calendar dst grid" node .uiverify/calendar-dst-grid.mjs
pooled "webkit: calendar dst grid" env ENGINE=webkit node .uiverify/calendar-dst-grid.mjs
pooled "calendar event contrast" node .uiverify/calendar-event-contrast.mjs
pooled "webkit: calendar event contrast" env ENGINE=webkit node .uiverify/calendar-event-contrast.mjs
pooled "calendar event keys" node .uiverify/calendar-event-keys.mjs
pooled "webkit: calendar event keys" env ENGINE=webkit node .uiverify/calendar-event-keys.mjs
pooled "calendar guests" node .uiverify/calendar-guests.mjs
pooled "webkit: calendar guests" env ENGINE=webkit node .uiverify/calendar-guests.mjs
pooled "calendar join" node .uiverify/calendar-join.mjs
pooled "webkit: calendar join" env ENGINE=webkit node .uiverify/calendar-join.mjs
pooled "calendar locale" node .uiverify/calendar-locale.mjs
pooled "webkit: calendar locale" env ENGINE=webkit node .uiverify/calendar-locale.mjs
pooled "calendar month bars" node .uiverify/calendar-month-bars.mjs
pooled "webkit: calendar month bars" env ENGINE=webkit node .uiverify/calendar-month-bars.mjs
pooled "calendar monthstep" node .uiverify/calendar-monthstep.mjs
pooled "webkit: calendar monthstep" env ENGINE=webkit node .uiverify/calendar-monthstep.mjs
pooled "calendar optimistic" node .uiverify/calendar-optimistic.mjs
pooled "webkit: calendar optimistic" env ENGINE=webkit node .uiverify/calendar-optimistic.mjs
pooled "calendar outbox" node .uiverify/calendar-outbox.mjs
pooled "webkit: calendar outbox" env ENGINE=webkit node .uiverify/calendar-outbox.mjs
pooled "calendar popover fits" node .uiverify/calendar-popover-fits.mjs
pooled "webkit: calendar popover fits" env ENGINE=webkit node .uiverify/calendar-popover-fits.mjs
pooled "calendar quick" node .uiverify/calendar-quick.mjs
pooled "webkit: calendar quick" env ENGINE=webkit node .uiverify/calendar-quick.mjs
pooled "calendar reminder card" node .uiverify/calendar-reminder-card.mjs
pooled "webkit: calendar reminder card" env ENGINE=webkit node .uiverify/calendar-reminder-card.mjs
pooled "calendar show as" node .uiverify/calendar-show-as.mjs
pooled "webkit: calendar show as" env ENGINE=webkit node .uiverify/calendar-show-as.mjs
pooled "calendar sidebar search" node .uiverify/calendar-sidebar-search.mjs
pooled "webkit: calendar sidebar search" env ENGINE=webkit node .uiverify/calendar-sidebar-search.mjs
pooled "calendar subscriptions" node .uiverify/calendar-subscriptions.mjs
pooled "webkit: calendar subscriptions" env ENGINE=webkit node .uiverify/calendar-subscriptions.mjs
pooled "calendar work week" node .uiverify/calendar-work-week.mjs
pooled "webkit: calendar work week" env ENGINE=webkit node .uiverify/calendar-work-week.mjs
# Contacts.
pooled "contacts address" node .uiverify/contacts-address.mjs
pooled "webkit: contacts address" env ENGINE=webkit node .uiverify/contacts-address.mjs
pooled "contacts company" node .uiverify/contacts-company.mjs
pooled "webkit: contacts company" env ENGINE=webkit node .uiverify/contacts-company.mjs
pooled "contacts export all" node .uiverify/contacts-export-all.mjs
pooled "webkit: contacts export all" env ENGINE=webkit node .uiverify/contacts-export-all.mjs
pooled "contacts fields" node .uiverify/contacts-fields.mjs
pooled "webkit: contacts fields" env ENGINE=webkit node .uiverify/contacts-fields.mjs
pooled "contacts keys" node .uiverify/contacts-keys.mjs
pooled "webkit: contacts keys" env ENGINE=webkit node .uiverify/contacts-keys.mjs
pooled "contacts merge" node .uiverify/contacts-merge.mjs
pooled "webkit: contacts merge" env ENGINE=webkit node .uiverify/contacts-merge.mjs
pooled "contacts quiet" node .uiverify/contacts-quiet.mjs
pooled "webkit: contacts quiet" env ENGINE=webkit node .uiverify/contacts-quiet.mjs
pooled "contacts reopen place" node .uiverify/contacts-reopen-place.mjs
pooled "webkit: contacts reopen place" env ENGINE=webkit node .uiverify/contacts-reopen-place.mjs
pooled "contacts sort by" node .uiverify/contacts-sort-by.mjs
pooled "webkit: contacts sort by" env ENGINE=webkit node .uiverify/contacts-sort-by.mjs
# Drive.
pooled "drive delete uploading" node .uiverify/drive-delete-uploading.mjs
pooled "webkit: drive delete uploading" env ENGINE=webkit node .uiverify/drive-delete-uploading.mjs
pooled "drive ends" node .uiverify/drive-ends.mjs
pooled "webkit: drive ends" env ENGINE=webkit node .uiverify/drive-ends.mjs
pooled "drive keep" node .uiverify/drive-keep.mjs
pooled "webkit: drive keep" env ENGINE=webkit node .uiverify/drive-keep.mjs
pooled "drive paste clash" node .uiverify/drive-paste-clash.mjs
pooled "webkit: drive paste clash" env ENGINE=webkit node .uiverify/drive-paste-clash.mjs
pooled "drive paste" node .uiverify/drive-paste.mjs
pooled "webkit: drive paste" env ENGINE=webkit node .uiverify/drive-paste.mjs
pooled "drive search" node .uiverify/drive-search.mjs
pooled "webkit: drive search" env ENGINE=webkit node .uiverify/drive-search.mjs
pooled "drive select" node .uiverify/drive-select.mjs
pooled "webkit: drive select" env ENGINE=webkit node .uiverify/drive-select.mjs
pooled "drive thumbs" node .uiverify/drive-thumbs.mjs
pooled "webkit: drive thumbs" env ENGINE=webkit node .uiverify/drive-thumbs.mjs
pooled "drive two downloads" node .uiverify/drive-two-downloads.mjs
pooled "webkit: drive two downloads" env ENGINE=webkit node .uiverify/drive-two-downloads.mjs
pooled "drive watch" node .uiverify/drive-watch.mjs
pooled "webkit: drive watch" env ENGINE=webkit node .uiverify/drive-watch.mjs
# Notes.
pooled "notes attachments" node .uiverify/notes-attachments.mjs
pooled "webkit: notes attachments" env ENGINE=webkit node .uiverify/notes-attachments.mjs
pooled "notes autosave quiet" node .uiverify/notes-autosave-quiet.mjs
pooled "webkit: notes autosave quiet" env ENGINE=webkit node .uiverify/notes-autosave-quiet.mjs
pooled "notes drawing link" node .uiverify/notes-drawing-link.mjs
pooled "webkit: notes drawing link" env ENGINE=webkit node .uiverify/notes-drawing-link.mjs
pooled "notes export" node .uiverify/notes-export.mjs
pooled "webkit: notes export" env ENGINE=webkit node .uiverify/notes-export.mjs
pooled "notes folder width" node .uiverify/notes-folder-width.mjs
pooled "webkit: notes folder width" env ENGINE=webkit node .uiverify/notes-folder-width.mjs
pooled "notes follow" node .uiverify/notes-follow.mjs
pooled "webkit: notes follow" env ENGINE=webkit node .uiverify/notes-follow.mjs
pooled "notes keys" node .uiverify/notes-keys.mjs
pooled "webkit: notes keys" env ENGINE=webkit node .uiverify/notes-keys.mjs
pooled "notes linetools" node .uiverify/notes-linetools.mjs
pooled "webkit: notes linetools" env ENGINE=webkit node .uiverify/notes-linetools.mjs
pooled "notes link schemes" node .uiverify/notes-link-schemes.mjs
pooled "webkit: notes link schemes" env ENGINE=webkit node .uiverify/notes-link-schemes.mjs
pooled "notes links pictures" node .uiverify/notes-links-pictures.mjs
pooled "webkit: notes links pictures" env ENGINE=webkit node .uiverify/notes-links-pictures.mjs
pooled "notes live caret" node .uiverify/notes-live-caret.mjs
pooled "webkit: notes live caret" env ENGINE=webkit node .uiverify/notes-live-caret.mjs
pooled "notes locked" node .uiverify/notes-locked.mjs
pooled "webkit: notes locked" env ENGINE=webkit node .uiverify/notes-locked.mjs
pooled "notes move checked" node .uiverify/notes-move-checked.mjs
pooled "webkit: notes move checked" env ENGINE=webkit node .uiverify/notes-move-checked.mjs
pooled "notes numbered" node .uiverify/notes-numbered.mjs
pooled "webkit: notes numbered" env ENGINE=webkit node .uiverify/notes-numbered.mjs
pooled "notes open quiet" node .uiverify/notes-open-quiet.mjs
pooled "webkit: notes open quiet" env ENGINE=webkit node .uiverify/notes-open-quiet.mjs
pooled "notes paste plain" node .uiverify/notes-paste-plain.mjs
pooled "webkit: notes paste plain" env ENGINE=webkit node .uiverify/notes-paste-plain.mjs
pooled "notes quote" node .uiverify/notes-quote.mjs
pooled "webkit: notes quote" env ENGINE=webkit node .uiverify/notes-quote.mjs
pooled "notes reopen place" node .uiverify/notes-reopen-place.mjs
pooled "webkit: notes reopen place" env ENGINE=webkit node .uiverify/notes-reopen-place.mjs
pooled "notes row menu" node .uiverify/notes-row-menu.mjs
pooled "webkit: notes row menu" env ENGINE=webkit node .uiverify/notes-row-menu.mjs
pooled "notes saved links" node .uiverify/notes-saved-links.mjs
pooled "webkit: notes saved links" env ENGINE=webkit node .uiverify/notes-saved-links.mjs
pooled "notes search marks" node .uiverify/notes-search-marks.mjs
pooled "webkit: notes search marks" env ENGINE=webkit node .uiverify/notes-search-marks.mjs
pooled "notes shared" node .uiverify/notes-shared.mjs
pooled "webkit: notes shared" env ENGINE=webkit node .uiverify/notes-shared.mjs
pooled "notes switch quiet" node .uiverify/notes-switch-quiet.mjs
pooled "webkit: notes switch quiet" env ENGINE=webkit node .uiverify/notes-switch-quiet.mjs
pooled "notes table typing" node .uiverify/notes-table-typing.mjs
pooled "webkit: notes table typing" env ENGINE=webkit node .uiverify/notes-table-typing.mjs
pooled "notes tags" node .uiverify/notes-tags.mjs
pooled "webkit: notes tags" env ENGINE=webkit node .uiverify/notes-tags.mjs
pooled "notes trash readonly" node .uiverify/notes-trash-readonly.mjs
pooled "webkit: notes trash readonly" env ENGINE=webkit node .uiverify/notes-trash-readonly.mjs
pooled "notes view options" node .uiverify/notes-view-options.mjs
pooled "webkit: notes view options" env ENGINE=webkit node .uiverify/notes-view-options.mjs
# Photos.
pooled "photos anchor" node .uiverify/photos-anchor.mjs
pooled "webkit: photos anchor" env ENGINE=webkit node .uiverify/photos-anchor.mjs
pooled "photos arrival" node .uiverify/photos-arrival.mjs
pooled "webkit: photos arrival" env ENGINE=webkit node .uiverify/photos-arrival.mjs
pooled "photos burst live" node .uiverify/photos-burst-live.mjs
pooled "webkit: photos burst live" env ENGINE=webkit node .uiverify/photos-burst-live.mjs
pooled "photos close" node .uiverify/photos-close.mjs
pooled "webkit: photos close" env ENGINE=webkit node .uiverify/photos-close.mjs
pooled "photos compact" node .uiverify/photos-compact.mjs
pooled "webkit: photos compact" env ENGINE=webkit node .uiverify/photos-compact.mjs
pooled "photos copy" node .uiverify/photos-copy.mjs
pooled "webkit: photos copy" env ENGINE=webkit node .uiverify/photos-copy.mjs
pooled "photos fullscreen" node .uiverify/photos-fullscreen.mjs
pooled "webkit: photos fullscreen" env ENGINE=webkit node .uiverify/photos-fullscreen.mjs
pooled "photos glide takeover" node .uiverify/photos-glide-takeover.mjs
pooled "webkit: photos glide takeover" env ENGINE=webkit node .uiverify/photos-glide-takeover.mjs
pooled "photos hidden lock" node .uiverify/photos-hidden-lock.mjs
pooled "webkit: photos hidden lock" env ENGINE=webkit node .uiverify/photos-hidden-lock.mjs
pooled "photos jump" node .uiverify/photos-jump.mjs
pooled "webkit: photos jump" env ENGINE=webkit node .uiverify/photos-jump.mjs
pooled "photos levels added" node .uiverify/photos-levels-added.mjs
pooled "webkit: photos levels added" env ENGINE=webkit node .uiverify/photos-levels-added.mjs
pooled "photos loading" node .uiverify/photos-loading.mjs
pooled "webkit: photos loading" env ENGINE=webkit node .uiverify/photos-loading.mjs
pooled "photos narrow" node .uiverify/photos-narrow.mjs
pooled "webkit: photos narrow" env ENGINE=webkit node .uiverify/photos-narrow.mjs
pooled "photos oldest at foot" node .uiverify/photos-oldest-at-foot.mjs
pooled "webkit: photos oldest at foot" env ENGINE=webkit node .uiverify/photos-oldest-at-foot.mjs
pooled "photos place still" node .uiverify/photos-place-still.mjs
pooled "webkit: photos place still" env ENGINE=webkit node .uiverify/photos-place-still.mjs
pooled "photos resize" node .uiverify/photos-resize.mjs
pooled "webkit: photos resize" env ENGINE=webkit node .uiverify/photos-resize.mjs
pooled "photos search place" node .uiverify/photos-search-place.mjs
pooled "webkit: photos search place" env ENGINE=webkit node .uiverify/photos-search-place.mjs
pooled "photos shared" node .uiverify/photos-shared.mjs
pooled "webkit: photos shared" env ENGINE=webkit node .uiverify/photos-shared.mjs
pooled "photos shortcuts" node .uiverify/photos-shortcuts.mjs
pooled "webkit: photos shortcuts" env ENGINE=webkit node .uiverify/photos-shortcuts.mjs
pooled "photos show over" node .uiverify/photos-show-over.mjs
pooled "webkit: photos show over" env ENGINE=webkit node .uiverify/photos-show-over.mjs
pooled "photos slideshow" node .uiverify/photos-slideshow.mjs
pooled "webkit: photos slideshow" env ENGINE=webkit node .uiverify/photos-slideshow.mjs
pooled "photos underlay" node .uiverify/photos-underlay.mjs
pooled "webkit: photos underlay" env ENGINE=webkit node .uiverify/photos-underlay.mjs
pooled "photos video" node .uiverify/photos-video.mjs
pooled "webkit: photos video" env ENGINE=webkit node .uiverify/photos-video.mjs
pooled "photos viewer frames" node .uiverify/photos-viewer-frames.mjs
pooled "webkit: photos viewer frames" env ENGINE=webkit node .uiverify/photos-viewer-frames.mjs
pooled "photos viewer gone" node .uiverify/photos-viewer-gone.mjs
pooled "webkit: photos viewer gone" env ENGINE=webkit node .uiverify/photos-viewer-gone.mjs
pooled "photos zoom step" node .uiverify/photos-zoom-step.mjs
pooled "webkit: photos zoom step" env ENGINE=webkit node .uiverify/photos-zoom-step.mjs
# Reminders.
pooled "reminders completed" node .uiverify/reminders-completed.mjs
pooled "webkit: reminders completed" env ENGINE=webkit node .uiverify/reminders-completed.mjs
pooled "reminders detail writes" node .uiverify/reminders-detail-writes.mjs
pooled "webkit: reminders detail writes" env ENGINE=webkit node .uiverify/reminders-detail-writes.mjs
pooled "reminders keys after photos" node .uiverify/reminders-keys-after-photos.mjs
pooled "webkit: reminders keys after photos" env ENGINE=webkit node .uiverify/reminders-keys-after-photos.mjs
pooled "reminders list icons" node .uiverify/reminders-list-icons.mjs
pooled "webkit: reminders list icons" env ENGINE=webkit node .uiverify/reminders-list-icons.mjs
pooled "reminders narrow" node .uiverify/reminders-narrow.mjs
pooled "webkit: reminders narrow" env ENGINE=webkit node .uiverify/reminders-narrow.mjs
pooled "reminders next below" node .uiverify/reminders-next-below.mjs
pooled "webkit: reminders next below" env ENGINE=webkit node .uiverify/reminders-next-below.mjs
pooled "reminders parity" node .uiverify/reminders-parity.mjs
pooled "webkit: reminders parity" env ENGINE=webkit node .uiverify/reminders-parity.mjs
pooled "reminders perf" node .uiverify/reminders-perf.mjs
pooled "webkit: reminders perf" env ENGINE=webkit node .uiverify/reminders-perf.mjs
pooled "reminders pinned order" node .uiverify/reminders-pinned-order.mjs
pooled "webkit: reminders pinned order" env ENGINE=webkit node .uiverify/reminders-pinned-order.mjs
pooled "reminders quick add" node .uiverify/reminders-quick-add.mjs
pooled "webkit: reminders quick add" env ENGINE=webkit node .uiverify/reminders-quick-add.mjs
pooled "reminders reopen place" node .uiverify/reminders-reopen-place.mjs
pooled "webkit: reminders reopen place" env ENGINE=webkit node .uiverify/reminders-reopen-place.mjs
pooled "reminders repeat allday" node .uiverify/reminders-repeat-allday.mjs
pooled "webkit: reminders repeat allday" env ENGINE=webkit node .uiverify/reminders-repeat-allday.mjs
pooled "reminders repeat end" node .uiverify/reminders-repeat-end.mjs
pooled "webkit: reminders repeat end" env ENGINE=webkit node .uiverify/reminders-repeat-end.mjs
pooled "reminders repeat tick" node .uiverify/reminders-repeat-tick.mjs
pooled "webkit: reminders repeat tick" env ENGINE=webkit node .uiverify/reminders-repeat-tick.mjs
pooled "reminders scheduled subtask" node .uiverify/reminders-scheduled-subtask.mjs
pooled "webkit: reminders scheduled subtask" env ENGINE=webkit node .uiverify/reminders-scheduled-subtask.mjs
pooled "reminders section drag" node .uiverify/reminders-section-drag.mjs
pooled "webkit: reminders section drag" env ENGINE=webkit node .uiverify/reminders-section-drag.mjs
pooled "reminders shortcuts" node .uiverify/reminders-shortcuts.mjs
pooled "webkit: reminders shortcuts" env ENGINE=webkit node .uiverify/reminders-shortcuts.mjs
pooled "reminders subtask fold" node .uiverify/reminders-subtask-fold.mjs
pooled "webkit: reminders subtask fold" env ENGINE=webkit node .uiverify/reminders-subtask-fold.mjs
pooled "reminders tab focus" node .uiverify/reminders-tab-focus.mjs
pooled "webkit: reminders tab focus" env ENGINE=webkit node .uiverify/reminders-tab-focus.mjs
pooled "reminders tags" node .uiverify/reminders-tags.mjs
pooled "webkit: reminders tags" env ENGINE=webkit node .uiverify/reminders-tags.mjs
pooled "reminders today allday" node .uiverify/reminders-today-allday.mjs
pooled "webkit: reminders today allday" env ENGINE=webkit node .uiverify/reminders-today-allday.mjs
# Settings.
pooled "settings drive folder" node .uiverify/settings-drive-folder.mjs
pooled "webkit: settings drive folder" env ENGINE=webkit node .uiverify/settings-drive-folder.mjs
pooled "settings export" node .uiverify/settings-export.mjs
pooled "webkit: settings export" env ENGINE=webkit node .uiverify/settings-export.mjs
pooled "settings flatpak" node .uiverify/settings-flatpak.mjs
pooled "webkit: settings flatpak" env ENGINE=webkit node .uiverify/settings-flatpak.mjs
pooled "settings free up" node .uiverify/settings-free-up.mjs
pooled "webkit: settings free up" env ENGINE=webkit node .uiverify/settings-free-up.mjs
pooled "settings icloud storage" node .uiverify/settings-icloud-storage.mjs
pooled "webkit: settings icloud storage" env ENGINE=webkit node .uiverify/settings-icloud-storage.mjs
pooled "settings narrow sections" node .uiverify/settings-narrow-sections.mjs
pooled "webkit: settings narrow sections" env ENGINE=webkit node .uiverify/settings-narrow-sections.mjs
pooled "settings nav" node .uiverify/settings-nav.mjs
pooled "webkit: settings nav" env ENGINE=webkit node .uiverify/settings-nav.mjs
pooled "settings no flip" node .uiverify/settings-no-flip.mjs
pooled "webkit: settings no flip" env ENGINE=webkit node .uiverify/settings-no-flip.mjs
pooled "settings photo cache" node .uiverify/settings-photo-cache.mjs
pooled "webkit: settings photo cache" env ENGINE=webkit node .uiverify/settings-photo-cache.mjs
pooled "settings scroll" node .uiverify/settings-scroll.mjs
pooled "webkit: settings scroll" env ENGINE=webkit node .uiverify/settings-scroll.mjs
pooled "settings sort checked" node .uiverify/settings-sort-checked.mjs
pooled "webkit: settings sort checked" env ENGINE=webkit node .uiverify/settings-sort-checked.mjs
pooled "settings storage" node .uiverify/settings-storage.mjs
pooled "webkit: settings storage" env ENGINE=webkit node .uiverify/settings-storage.mjs
pooled "settings windows" node .uiverify/settings-windows.mjs
pooled "webkit: settings windows" env ENGINE=webkit node .uiverify/settings-windows.mjs
pooled "settings window theme" node .uiverify/settings-window-theme.mjs
pooled "webkit: settings window theme" env ENGINE=webkit node .uiverify/settings-window-theme.mjs
pooled "settings connections" node .uiverify/settings-connections.mjs
pooled "webkit: settings connections" env ENGINE=webkit node .uiverify/settings-connections.mjs
pooled "settings connections add" node .uiverify/settings-connections-add.mjs
pooled "webkit: settings connections add" env ENGINE=webkit node .uiverify/settings-connections-add.mjs
pooled "settings connections approval" node .uiverify/settings-connections-approval.mjs
pooled "webkit: settings connections approval" env ENGINE=webkit node .uiverify/settings-connections-approval.mjs
pooled "settings connections activity" node .uiverify/settings-connections-activity.mjs
pooled "webkit: settings connections activity" env ENGINE=webkit node .uiverify/settings-connections-activity.mjs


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
# The checks that measure time, alone on a quiet machine (the Rust lane may still be running, so
# it is waited for first).
if [ -n "$rust_pid" ]; then
  wait "$rust_pid"; rust_rc=$?
  cat "$out/rust.log"; [ "$rust_rc" -eq 0 ] || fail=1
fi
# Each engine warmed first: the first launch after the build measured a cold disk, not the app.
step "warm the browsers" bash -c 'node .uiverify/warm.mjs && ENGINE=webkit node .uiverify/warm.mjs'
for t in "${later[@]}"; do
  if [ -z "${GATE_SHARD:-}" ]; then eval "run_step \"\${t%%$'\x1f'*}\" ${t#*$'\x1f'}"; continue; fi
  # On the gate a timed suite that misses its budget is measured once more: a GitHub runner is a
  # shared machine, and one switch there took 865 ms where every other run took 210-420 (12 Dec).
  # A slowness that is real misses twice; one that passes the second time is named, as below.
  printf '\n\033[1m── %s ──\033[0m\n' "${t%%$'\x1f'*}"
  if eval "${t#*$'\x1f'}"; then printf '\033[32mok\033[0m\n'; continue; fi
  printf '\033[33mmissed: measured once more\033[0m\n'
  if eval "${t#*$'\x1f'}"; then
    printf '\033[32mok\033[0m\n'
    printf '::warning title=Passed only measured again::%s missed its budget once and passed the second time\n' "${t%%$'\x1f'*}"
  else printf '\033[31mFAILED\033[0m\n'; fail=1; fi
done
# On GitHub's runners (two browsers to four cores, no GPU, WebKit drawing in software) a suite
# now and then misses a frame in the pool that it never misses alone: each failed one runs again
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
