#!/usr/bin/env bash
# Checks commits for blocked co-author emails and Anthropic metadata.
set -euo pipefail

anthropic_email='[^<>[:space:]]+@anthropic\.com'
anthropic_trailer="^(Co-Authored-By:[^<>]*<)${anthropic_email}(>)"
claude_session_trailer='^Claude-Session:'
replacement_email='99463792+otternaut-bot@users.noreply.github.com'
replacement_email_pattern=${replacement_email//./[.]}
replacement_email_pattern=${replacement_email_pattern//+/[+]}
identity_pattern="(<$anthropic_email>|^otterbot <$replacement_email_pattern>)$"
other_blocked_trailers='^Co-Authored-By:.*<((copilot@github\.com)|(noreply@github\.com)|(198982749\+Copilot@users\.noreply\.github\.com)|(cursoragent@cursor\.com)|(noreply@cursor\.sh)|(noreply@openai\.com)|(codex@openai\.com)|(noreply@aider\.chat)|(aider@aider\.chat)|(noreply@google\.com)|(gemini-cli@google\.com)|(noreply@cognition\.ai)|([^<>[:space:]]+\[bot\]@users\.noreply\.github\.com))>'

usage() {
	cat <<'EOF'
Usage: scripts/check-commit-emails.sh [--force] [--fix]
         [--strip-claude-session|--keep-claude-session] [START_COMMIT]

  START_COMMIT  Check from this commit through HEAD, including START_COMMIT.
  --force       Include already-pushed commits outside the default branch.
                On the default branch, pass START_COMMIT to do this.
  --fix         Replace Anthropic co-author emails with the otternaut-bot email.
                Rename Anthropic and legacy otterbot identities to Otternaut.
                Remove Claude-Session trailers unless --keep-claude-session.
                Rewrites the current branch and saves a local backup ref.
                Rewritten commits lose their signatures.
  --strip-claude-session
                Remove Claude-Session trailers during --fix and flag commits
                that contain them. This is the default.
  --keep-claude-session
                Leave Claude-Session trailers alone.

Without START_COMMIT or --force, checks commits absent from all remote-tracking refs.
EOF
}

die() {
	echo "check-commit-emails.sh: $*" >&2
	exit 1
}

force=false
fix=false
strip_claude_session=true
start=
while [ $# -gt 0 ]; do
	case "$1" in
	--force) force=true ;;
	--fix) fix=true ;;
	--strip-claude-session) strip_claude_session=true ;;
	--keep-claude-session) strip_claude_session=false ;;
	-h | --help) usage; exit 0 ;;
	-*) die "Unknown option: $1 (see --help)" ;;
	*)
		[ -z "$start" ] || die "Expected at most one START_COMMIT"
		start=$1
		;;
	esac
	shift
done

branch=$(git symbolic-ref --quiet HEAD) || branch=
exclude=(--remotes)
if [ -n "$start" ]; then
	start_commit=$(git rev-parse --quiet --verify --end-of-options "$start^{commit}") ||
		die "Not a commit: $start"
	git merge-base --is-ancestor "$start_commit" HEAD || die "START_COMMIT must be reachable from HEAD"
	exclude=("$start_commit^@")
elif $force; then
	# Prefer the current branch's remote default, with main/master for local clones.
	remote=$(git config --get "branch.${branch#refs/heads/}.remote") || remote=origin
	base=$(git symbolic-ref --quiet "refs/remotes/$remote/HEAD") || base=
	if [ -n "$base" ]; then
		default_branch="refs/heads/${base#refs/remotes/"$remote"/}"
	elif git show-ref --verify --quiet refs/heads/main; then
		default_branch=refs/heads/main
	elif git show-ref --verify --quiet refs/heads/master; then
		default_branch=refs/heads/master
	else
		die "Cannot find the default branch. Pass START_COMMIT."
	fi
	[ "$branch" != "$default_branch" ] || die "Pass START_COMMIT to include pushed commits on the default branch"
	exclude=()
	for ref in "$base" "$default_branch"; do
		if [ -n "$ref" ] && git show-ref --verify --quiet "$ref"; then
			exclude+=("$ref")
		fi
	done
	[ ${#exclude[@]} -gt 0 ] || die "Cannot resolve the default branch. Pass START_COMMIT."
fi

log() {
	git log --no-notes --no-show-signature --no-use-mailmap --format='%at %H %ar%x09%h  %s' \
		-i -E "$@" HEAD --not "${exclude[@]}" --
}

scan() {
	{
		log --grep="$anthropic_trailer" "$@"
		if $strip_claude_session; then
			log --grep="$claude_session_trailer"
		fi
		log --author="$identity_pattern"
		log --committer="$identity_pattern"
	} | sort -k1,1nr -k2,2 -u | cut -d' ' -f3-
}

if $fix; then
	fixable_commits=$(scan)
	if [ -n "$fixable_commits" ]; then
		[ -n "$branch" ] || die "Check out a branch before using --fix"
		tip=$(git rev-parse HEAD)
		backup="refs/backup/check-commit-emails/$tip"
		msg_filter='LC_ALL=C sed -E "s|$CHECK_COMMIT_EMAILS_TRAILER|\1$CHECK_COMMIT_EMAILS_REPLACEMENT\2|I"'
		if $strip_claude_session; then
			msg_filter+=' | LC_ALL=C sed -E "/$CHECK_COMMIT_EMAILS_CLAUDE_SESSION/Id" | LC_ALL=C sed -E -e ":a" -e "/^\n*\$/ { \$d; N; ba; }"'
		fi
		CHECK_COMMIT_EMAILS_IDENTITY="$identity_pattern" \
		CHECK_COMMIT_EMAILS_TRAILER="$anthropic_trailer" \
		CHECK_COMMIT_EMAILS_CLAUDE_SESSION="$claude_session_trailer" \
		CHECK_COMMIT_EMAILS_REPLACEMENT="$replacement_email" FILTER_BRANCH_SQUELCH_WARNING=1 \
			git filter-branch --original "$backup" \
			--env-filter '
				needs_identity_fix() {
					printf "%s <%s>\n" "$1" "$2" | LC_ALL=C grep -Eiq "$CHECK_COMMIT_EMAILS_IDENTITY"
				}
				if needs_identity_fix "$GIT_AUTHOR_NAME" "$GIT_AUTHOR_EMAIL"; then
					GIT_AUTHOR_NAME=Otternaut
					GIT_AUTHOR_EMAIL=$CHECK_COMMIT_EMAILS_REPLACEMENT
				fi
				if needs_identity_fix "$GIT_COMMITTER_NAME" "$GIT_COMMITTER_EMAIL"; then
					GIT_COMMITTER_NAME=Otternaut
					GIT_COMMITTER_EMAIL=$CHECK_COMMIT_EMAILS_REPLACEMENT
				fi
			' \
			--msg-filter "$msg_filter" \
			-- "$branch" --not "${exclude[@]}" --
		echo "Original branch saved at $backup/$branch"
	fi
fi

bad=$(scan --grep="$other_blocked_trailers")
if [ -n "$bad" ]; then
	echo "check-commit-emails.sh: Found commits with blocked emails or outdated identities" >&2
	printf '%s\n' "$bad" | column -t -s $'\t' >&2
	exit 1
fi
