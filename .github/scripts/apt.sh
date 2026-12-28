#!/usr/bin/env bash
# Installs Ubuntu packages on a GitHub runner: .github/scripts/apt.sh <package>...
#
# A mirror can hold a job up without failing. On 26 December one of four gate jobs, all started in
# the same minute, fetched the same 249 MB at 0.25 MB/s and took 16 minutes; the others took 3
# seconds. A trickle never trips apt's own timeout, so a download gets a minute and a half (it
# takes seconds) and is then carried on from the next mirror, what it had kept.
set -euo pipefail

apt=(apt-get -o Acquire::Retries=3 -o Acquire::http::Timeout=20 -o Acquire::https::Timeout=20)
install=(install -y --no-install-recommends "$@")

# The runner also lists Microsoft's package source, which nothing here installs from; its outages
# failed whole jobs (HTTP 403, 11 December). And no manual pages are indexed, nor every file
# synced to disk, on a machine thrown away after the job.
sudo rm -f /etc/apt/sources.list.d/microsoft-prod.* /var/lib/man-db/auto-update
echo 'force-unsafe-io' | sudo tee /etc/dpkg/dpkg.cfg.d/unsafe-io >/dev/null

mirrors=(http://azure.archive.ubuntu.com/ubuntu/ http://mirrors.edge.kernel.org/ubuntu/ http://archive.ubuntu.com/ubuntu/)
for try in 0 1 2 3; do
  for n in 0 1 2; do printf '%s\tpriority:%d\n' "${mirrors[(try + n) % 3]}" $((n + 1)); done | sudo tee /etc/apt/apt-mirrors.txt >/dev/null
  if sudo timeout 60 "${apt[@]}" update && sudo timeout 90 "${apt[@]}" "${install[@]}" --download-only; then break; fi
  echo "::warning::The package mirror was slow or failed (try $((try + 1))); trying the next one."
done
# From what was fetched; only if every try fell short does this fetch the rest, however long it takes.
sudo DEBIAN_FRONTEND=noninteractive "${apt[@]}" "${install[@]}"
