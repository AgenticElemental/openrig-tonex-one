#!/usr/bin/env bash
# Publish-time watchdog for a tag's "macOS build" workflow (macos.yml), for any OpenRig mirror repo.
# Run it in the background right after publishing a release, including pre-releases (the repo's
# macos-guard.yml only covers the latest release). It:
#   - stops (exit 0) once the release has its -macOS.dmg;
#   - waits while a build is queued or running;
#   - re-runs a build that never got a runner (cancelled / startup_failure / timed_out / stale), or one
#     that finished before the release existed (its attach step had nothing to upload to);
#   - starts a build if the tag push started none within 10 minutes;
#   - stops (exit 2) on a failure in a real step: a re-run can't fix code, look at the run.
# Gives up after 3 re-runs or 3 hours (exit 3 / 4). Needs `gh` signed in.
# Usage: bash core/packaging/macos-watchdog.sh <owner/repo> <tag>
R=$1; TAG=$2; MAX=3; tries=0; ok_seen=0; start=$(date +%s)
log() { echo "$(date +%H:%M:%S) $*"; }
while :; do
  if gh release view "$TAG" -R $R --json assets --jq '.assets[].name' 2>/dev/null | grep -q -- '-macOS\.dmg$'; then
    log "DONE: macOS files attached to $TAG"; gh release view "$TAG" -R $R --json assets --jq '.assets[].name' | grep macOS; exit 0
  fi
  run=$(gh run list -R $R --workflow macos.yml --branch "$TAG" --limit 1 --json databaseId,status,conclusion \
        --jq '.[0] | "\(.databaseId) \(.status) \(.conclusion)"' 2>/dev/null)
  read -r id status concl <<<"$run"
  elapsed=$(( $(date +%s) - start ))
  if [ -z "$id" ] || [ "$id" = null ]; then
    if [ $elapsed -gt 600 ]; then
      [ $tries -ge $MAX ] && { log "GAVE UP: no build started after $tries tries"; exit 3; }
      tries=$((tries+1)); log "no build for $TAG after 10 min: starting one (try $tries)"
      gh workflow run macos.yml -R $R --ref "$TAG"
    else log "waiting for the tag push to start a build"; fi
  elif [ "$status" != completed ]; then
    log "run $id $status"
  else
    case "$concl" in
      success)
        # Finished before the release existed, so its attach step had nothing to upload to: re-run.
        ok_seen=$((ok_seen+1))
        if [ $ok_seen -ge 3 ]; then
          [ $tries -ge $MAX ] && { log "GAVE UP: run $id succeeded but attached nothing"; exit 3; }
          tries=$((tries+1)); ok_seen=0; log "run $id succeeded without attaching: re-running (try $tries)"
          gh run rerun "$id" -R $R
        else log "run $id succeeded; waiting for the attach step's upload"; fi ;;
      cancelled|startup_failure|timed_out|stale)
        [ $tries -ge $MAX ] && { log "GAVE UP: run $id $concl after $tries re-runs"; exit 3; }
        tries=$((tries+1)); log "run $id $concl (no runner?): re-running (try $tries)"
        gh run rerun "$id" -R $R ;;
      *) log "FAILED: run $id ended $concl in a real step, not re-running: https://github.com/$R/actions/runs/$id"; exit 2 ;;
    esac
  fi
  [ $elapsed -gt 10800 ] && { log "GAVE UP: 3 hours without macOS files"; exit 4; }
  sleep 120
done
