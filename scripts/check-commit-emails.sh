#!/usr/bin/env bash
# Fails when a commit on HEAD mentions an Anthropic or Cursor email.
#
# Usage: scripts/check-commit-emails.sh [START_COMMIT]
#
# Checks START_COMMIT through HEAD (inclusive). Without it, checks the commits
# not yet pushed to any remote.
set -euo pipefail

pattern='^Co-Authored-By:.*<((noreply@anthropic\.com)|(copilot@github\.com)|(noreply@github\.com)|(198982749\+Copilot@users\.noreply\.github\.com)|(cursoragent@cursor\.com)|(noreply@cursor\.sh)|(noreply@openai\.com)|(codex@openai\.com)|(noreply@aider\.chat)|(aider@aider\.chat)|(noreply@google\.com)|(gemini-cli@google\.com)|(noreply@cognition\.ai)|([^<>[:space:]]+\[bot\]@users\.noreply\.github\.com))>'

if [ $# -gt 0 ]; then
	if ! git rev-parse --quiet --verify "$1^{commit}" >/dev/null; then
		echo "check-commit-emails.sh: Not a commit: $1" >&2
		exit 1
	fi
	exclude="$1^@" # Refer to the parent of the passed commit, so the passed commit is checked.
else
	exclude=--remotes
fi
log() {
	git log HEAD --not "$exclude" -i -E --format='%at %ar%x09%h  %s' "$@"
}
bad=$({
	log --grep="$pattern"
	log --author="$pattern"
	log --committer="$pattern"
} | sort -ru | cut -d' ' -f2- | column -t -s $'\t')
if [ -n "$bad" ]; then
	echo "check-commit-emails.sh: Found commits with metadata matching exclude patterns" >&2
	echo "$bad" >&2
	exit 1
fi
