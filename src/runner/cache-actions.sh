#!/bin/sh
# Runs after each job. Saves the actions the job used, so that the next job
# copies them from disk. The runner reads this cache but never fills it.
# A failure here must not fail the job, and the runner starts this with `-e`.
set +e
cache=$ACTIONS_RUNNER_ACTION_ARCHIVE_CACHE
[ -d "$cache" ] || exit 0

find "$cache" -type f -mtime +30 -delete 2>/dev/null
find "$(dirname "$0")/_diag" -name 'Worker_*.log' -mtime -1 -exec cat {} + 2>/dev/null |
    grep -Eo "action archive '[A-Za-z0-9._-]+/[A-Za-z0-9._-]+@[0-9a-f]{40}' already" |
    cut -d"'" -f2 | sort -u |
    while IFS=@ read -r repository sha; do
        folder=$cache/$(printf %s "$repository" | tr / _)
        [ -f "$folder/$sha.tar.gz" ] && continue
        mkdir -p "$folder" && partial=$(mktemp "$folder/partial.XXXXXX") || continue
        # No token: private actions answer 404 and stay uncached.
        if curl -fsSL --connect-timeout 5 --max-time 30 -o "$partial" \
            "https://codeload.github.com/$repository/tar.gz/$sha" &&
            tar -tzf "$partial" >/dev/null; then
            mv "$partial" "$folder/$sha.tar.gz"
            echo "cached $repository"
        else
            rm -f "$partial"
        fi
    done
exit 0
