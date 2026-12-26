#!/usr/bin/env bash
# Pull one copy's rows into git on a fixed branch, commit them, push the
# branch without force, and open one pull request for a person to review.
# A schedule runs it: docs/examples/data-sync.yml in GitHub Actions, or
# cron or launchd on your own computer. docs/data-sync.md is its guide.
#
# Settings, from the environment:
#   SYNC_SITE            The site folder, absolute. Required.
#   SYNC_COPY            The copy to pull from, such as pages. Required.
#   SYNC_STATE           The state folder, absolute, outside every checkout. Required.
#   SYNC_ADAPTERS        The adapters file, absolute, outside every checkout. Required.
#   SYNC_DATA            The data root, absolute, for a site whose rows live in a
#                        data repository. Unset: the rows live beside the site.
#   SYNC_BRANCH          The branch the rows go to. Default sitesync/data-sync.
#   SYNC_DEFAULT_BRANCH  The default branch of the repository that holds the rows.
#                        Default main.
#   SYNC_REMOTE          The remote to push to. Default origin.
#   SYNC_PR              github: open a pull request with gh when none is open.
#                        none: push the branch only. Default github.
#   SITESYNC             The sitesync program. Default sitesync.
#
# Exit status: 0 nothing new, or rows pushed; 1 the pull was not a full copy
# (rows it read are pushed); anything else, an error, and nothing is pushed.
# The script prints no row: only what `sitesync pull` prints, which for a
# site with a data repository is counts.
set -euo pipefail

die() {
  echo "data-sync: $*" >&2
  exit 2
}

site=${SYNC_SITE:?SYNC_SITE is required}
copy=${SYNC_COPY:?SYNC_COPY is required}
state=${SYNC_STATE:?SYNC_STATE is required}
adapters=${SYNC_ADAPTERS:?SYNC_ADAPTERS is required}
data=${SYNC_DATA:-}
branch=${SYNC_BRANCH:-sitesync/data-sync}
default=${SYNC_DEFAULT_BRANCH:-main}
remote=${SYNC_REMOTE:-origin}
pr=${SYNC_PR:-github}
sitesync=${SITESYNC:-sitesync}

case "$pr" in github | none) ;; *) die "SYNC_PR must be github or none" ;; esac
for p in "$site" "$state" "$adapters" ${data:+"$data"}; do
  case "$p" in /*) ;; *) die "$p: give an absolute path" ;; esac
done
[ -d "$state" ] || die "$state: the state folder does not exist"

# One run at a time: a second run that starts while one holds the lock
# stops and changes nothing.
lock="$state/data-sync.lock"
mkdir "$lock" 2> /dev/null || die "another data-sync run holds $lock"
trap 'rmdir "$lock"' EXIT

rows_dir=${data:-$site}
repo=$(git -C "$rows_dir" rev-parse --show-toplevel)
cd "$repo"
[ -z "$(git status --porcelain)" ] || die "$repo has uncommitted changes"

# Start from the branch as the remote holds it, with the default branch
# merged in, or from the default branch when the remote has no such branch.
git fetch --quiet "$remote" "refs/heads/$default:refs/remotes/$remote/$default"
# A commit an earlier run made and could not push is kept: the run stops
# rather than move the branch past it.
if git rev-parse --verify --quiet "refs/heads/$branch" > /dev/null &&
  [ -n "$(git rev-list -n 1 "refs/heads/$branch" --not --remotes="$remote")" ]; then
  die "$branch holds a commit that was never pushed; push it or remove it, then run again"
fi
if git ls-remote --exit-code --heads "$remote" "$branch" > /dev/null; then
  git fetch --quiet "$remote" "refs/heads/$branch:refs/remotes/$remote/$branch"
  git switch --quiet -C "$branch" "refs/remotes/$remote/$branch"
  git merge --quiet --no-edit -m "🔀 merge $default into $branch" "refs/remotes/$remote/$default"
  had_branch=true
else
  git switch --quiet -C "$branch" "refs/remotes/$remote/$default"
  had_branch=false
fi
start=$(git rev-parse HEAD)

# Move the branch back to what the remote holds, dropping only the merge
# this run made, when the run pushes nothing.
push_nothing() {
  if [ "$had_branch" = true ]; then
    git reset --quiet --keep "refs/remotes/$remote/$branch"
  fi
}

args=(pull "$site" --from "$copy" --state "$state" --adapters "$adapters" --detailed-exitcode)
if [ -n "$data" ]; then
  args+=(--data "$data" --data-default-branch "$default")
else
  args+=(--default-branch "$default")
fi
status=0
"$sitesync" "${args[@]}" || status=$?
case "$status" in
  0)
    push_nothing
    echo "data-sync: nothing new from $copy"
    exit 0
    ;;
  1 | 3) ;;
  *)
    push_nothing
    echo "data-sync: sitesync pull exited $status; nothing was pushed" >&2
    exit "$status"
    ;;
esac

git add -A -- "$rows_dir"
if ! git diff --cached --quiet; then
  git commit --quiet -m "🍱 chore(data): pull rows from $copy"
fi
if [ "$(git rev-parse HEAD)" != "$start" ] || [ "$had_branch" = true ]; then
  if [ "$(git rev-parse HEAD)" != "$(git rev-parse --verify --quiet "refs/remotes/$remote/$branch" || true)" ]; then
    # A push without force: it fails when another run moved the branch.
    git push --quiet "$remote" "HEAD:refs/heads/$branch"
  fi
  if [ "$pr" = github ] && [ "$(git rev-parse HEAD)" != "$(git rev-parse "refs/remotes/$remote/$default")" ]; then
    open=$(gh pr list --head "$branch" --base "$default" --state open --json number --jq length)
    if [ "$open" = 0 ]; then
      gh pr create --head "$branch" --base "$default" \
        --title "Pull rows from $copy" \
        --body "Rows that readers wrote on the $copy copy, pulled by data-sync.sh. Review them before you merge."
    fi
  fi
fi

if [ "$status" -eq 1 ]; then
  echo "data-sync: the pull was not a full copy of $copy; the rows it read are on $branch" >&2
  exit 1
fi
