#!/usr/bin/env bash
# Publish-time watchdog for a tag's "macOS build" workflow (macos.yml), for any OpenRig mirror repo.
# Run it in the background right after publishing a release, including pre-releases (the repo's
# macos-guard.yml only covers the latest release). It:
#   - stops (exit 0) once the release has its -macOS.dmg;
#   - waits while a build is queued or running;
#   - dispatches a fresh run on startup_failure, and re-runs failed jobs (falling back to a full
#     rerun if GitHub refuses --failed) on cancelled / timed_out / stale;
#   - starts a build if the tag push started none within 10 minutes;
#   - on a failure in a real step, says so loudly (look at the run: a re-run can't fix code) and
#     re-runs failed jobs anyway (falling back to a full rerun).
# Every re-run or new build waits a cool-down first (5, 10, 20, 40, then 60 min each time), so it
# never hammers GitHub's runners or API; it checks every 2 min in between.
# It never gives up: it stops only once the files are attached (exit 0). Needs `gh` signed in.
# Usage: bash core/packaging/macos-watchdog.sh <owner/repo> <tag>
R=$1; TAG=$2; tries=0; ok_seen=0; start=$(date +%s)
log() { echo "$(date +%H:%M:%S) $*"; }
# Cool-down before re-run number $tries: 5, 10, 20, 40, then 60 minutes.
cool() { local m=$(( 5 << (tries - 1) )); [ $tries -gt 4 ] && m=60; log "cooling down $m min before that"; sleep $(( m * 60 )); }
rerun_failed_or_full() {
  local run_id="$1"
  gh run rerun "$run_id" -R "$R" --failed || gh run rerun "$run_id" -R "$R"
}
while :; do
  if gh release view "$TAG" -R "$R" --json assets --jq '.assets[].name' 2>/dev/null | grep -q -- '-macOS\.dmg$'; then
    log "DONE: macOS files attached to $TAG"; gh release view "$TAG" -R "$R" --json assets --jq '.assets[].name' | grep macOS; exit 0
  fi
  run=$(gh run list -R "$R" --workflow macos.yml --branch "$TAG" --limit 1 --json databaseId,status,conclusion \
        --jq '.[0] | "\(.databaseId) \(.status) \(.conclusion)"' 2>/dev/null)
  read -r id status concl <<<"$run"
  elapsed=$(( $(date +%s) - start ))
  if [ -z "$id" ] || [ "$id" = null ]; then
    if [ $elapsed -gt 600 ]; then
      tries=$((tries+1)); log "no build for $TAG after 10 min: starting one (try $tries)"
      cool; gh workflow run macos.yml -R "$R" --ref "$TAG"; start=$(date +%s)
    else log "waiting for the tag push to start a build"; fi
  elif [ "$status" != completed ]; then
    log "run $id $status"
  else
    # A job GitHub never found a runner for ("not acquired by Runner", macOS capacity) ends
    # cancelled, but the run as a whole says failure: judge by the jobs.
    if [ "$concl" = failure ]; then
      jobs=$(gh run view "$id" -R "$R" --json jobs --jq '[.jobs[].conclusion] | unique | join(",")' 2>/dev/null)
      case ",$jobs," in
        *,failure,*) ;;
        *,cancelled,*|*,timed_out,*) concl=cancelled ;;
      esac
    fi
    case "$concl" in
      success)
        # Finished before the release existed, so its attach step had nothing to upload to: re-run.
        ok_seen=$((ok_seen+1))
        if [ $ok_seen -ge 3 ]; then
          tries=$((tries+1)); ok_seen=0; log "run $id succeeded without attaching: re-running (try $tries)"
          cool; gh run rerun "$id" -R "$R"
        else log "run $id succeeded; waiting for the attach step's upload"; fi ;;
      startup_failure)
        tries=$((tries+1)); log "run $id startup_failure: dispatching a fresh run (try $tries)"
        cool; gh workflow run macos.yml -R "$R" --ref "$TAG" ;;
      cancelled|timed_out|stale)
        tries=$((tries+1)); log "run $id $concl (no runner?): re-running failed jobs (try $tries)"
        cool; rerun_failed_or_full "$id" ;;
      *)
        tries=$((tries+1))
        log "FAILED STEP: run $id ended $concl, look at it: https://github.com/$R/actions/runs/$id"
        log "re-running failed jobs anyway (try $tries); this watchdog stops only when the files are attached"
        cool; rerun_failed_or_full "$id" ;;
    esac
  fi
  sleep 120
done
