#!/usr/bin/env bash
# Bring each copy of one site in line with the head of the default branch:
# build, plan each copy, apply a plan that has steps, commit and push the
# copy's record, and report each copy as a GitHub deployment. A schedule or
# a merge event runs it, on a clone used for nothing else.
# docs/reconcile.md is its guide.
#
# Settings, from the environment:
#   RECONCILE_SITE            The site folder, absolute, in the clone. Required.
#   RECONCILE_COPIES          The copies to bring in line, separated by spaces,
#                             such as "pages claude". Required.
#   RECONCILE_STATE           The state folder for the lock, absolute, outside
#                             every checkout. For a site with data it is also
#                             sitesync's --state folder: it holds the export,
#                             the builds and the records. Required.
#   RECONCILE_ADAPTERS        The adapters file, absolute, outside every
#                             checkout. Required.
#   RECONCILE_BUILD           The command that builds the site, run with sh -c
#                             at the top of the clone. It must write
#                             SITE/dist/<copy>/ for each copy, or for a site
#                             with data, read STATE/export/ and write
#                             STATE/dist/<copy>/. Required.
#   RECONCILE_DATA            For a site whose manifest says data: the data
#                             root, absolute, in a clone of the data repository
#                             used for nothing else. The copies' records are
#                             kept there, in records/<copy>.json. Unset: the
#                             site keeps its rows beside its code.
#   RECONCILE_DATA_DEFAULT_BRANCH The data repository's default branch.
#                             Default main.
#   RECONCILE_DATA_REMOTE     The data clone's remote. Default origin.
#   RECONCILE_DEFAULT_BRANCH  The default branch. Default main.
#   RECONCILE_REMOTE          The remote to fetch from and push to. Default origin.
#   RECONCILE_DEPLOYMENTS     github: report each copy as a GitHub deployment
#                             with gh. none: report nothing. Default github.
#   RECONCILE_REPOSITORY      The GitHub repository, owner/name. Required with
#                             RECONCILE_DEPLOYMENTS=github.
#   RECONCILE_ADDRESSES       record: a success status links to the copy's
#                             address, read from its record. none: statuses
#                             only, with no address. Default record. A site
#                             with data allows only none, because its records
#                             stay in the private data repository.
#   RECONCILE_CLAIM_SECONDS   How long another run's unreleased claim on the
#                             same commit holds this run off. Default 3600.
#   SITESYNC                  The sitesync program. Default sitesync.
#
# Output: a run that reaches the copies ends with one line on standard
# output, "reconcile: deployed: A; queued: B; current: C", each list the
# copies in that state or "none": deployed copies were published and their
# records pushed, queued copies wait for an agent session and nothing was
# pushed for them, and current copies already showed the head.
#
# Exit status: 0 every copy shows the head and its record is pushed; 4 a copy
# needs an agent session and none failed; 2 the lock, a dirty clone, another
# run's claim or a refused push; any other status is that of export, plan or
# apply.
set -euo pipefail

die() {
  echo "reconcile: $*" >&2
  exit 2
}

site=${RECONCILE_SITE:?RECONCILE_SITE is required}
copies=${RECONCILE_COPIES:?RECONCILE_COPIES is required}
state=${RECONCILE_STATE:?RECONCILE_STATE is required}
adapters=${RECONCILE_ADAPTERS:?RECONCILE_ADAPTERS is required}
build=${RECONCILE_BUILD:?RECONCILE_BUILD is required}
default=${RECONCILE_DEFAULT_BRANCH:-main}
remote=${RECONCILE_REMOTE:-origin}
deployments=${RECONCILE_DEPLOYMENTS:-github}
repository=${RECONCILE_REPOSITORY:-}
claim_seconds=${RECONCILE_CLAIM_SECONDS:-3600}
data=${RECONCILE_DATA:-}
data_default=${RECONCILE_DATA_DEFAULT_BRANCH:-main}
data_remote=${RECONCILE_DATA_REMOTE:-origin}
sitesync=${SITESYNC:-sitesync}
if [ -n "$data" ]; then addresses=${RECONCILE_ADDRESSES:-none}; else addresses=${RECONCILE_ADDRESSES:-record}; fi

case "$deployments" in github | none) ;; *) die "RECONCILE_DEPLOYMENTS must be github or none" ;; esac
if [ "$deployments" = github ]; then
  case "$repository" in
    */*) ;;
    *) die "RECONCILE_REPOSITORY must be owner/name with RECONCILE_DEPLOYMENTS=github" ;;
  esac
fi
case "$addresses" in record | none) ;; *) die "RECONCILE_ADDRESSES must be record or none" ;; esac
if [ -n "$data" ] && [ "$addresses" = record ]; then
  die "RECONCILE_ADDRESSES=record with RECONCILE_DATA would send a copy's address from the private data repository to GitHub"
fi
case "$claim_seconds" in '' | *[!0-9]*) die "RECONCILE_CLAIM_SECONDS must be a number of seconds" ;; esac
for p in "$site" "$state" "$adapters" ${data:+"$data"}; do
  case "$p" in /*) ;; *) die "$p: give an absolute path" ;; esac
done
[ -d "$state" ] || die "$state: the state folder does not exist"
for copy in $copies; do
  case "$copy" in *[!a-z0-9_-]* | -*) die "$copy: not a copy name" ;; esac
done

# One run at a time: a second run that starts while one holds the lock
# stops and changes nothing.
lock="$state/reconcile.lock"
mkdir "$lock" 2> /dev/null || die "another reconcile run holds $lock"
trap 'rmdir "$lock"' EXIT

repo=$(git -C "$site" rev-parse --show-toplevel)
cd "$repo"
[ -z "$(git status --porcelain)" ] || die "$repo has uncommitted changes"
# A site with data: the clone of the data repository, and the data root's
# path in it, where the copies' records are kept.
if [ -n "$data" ]; then
  data_repo=$(git -C "$data" rev-parse --show-toplevel)
  [ "$data_repo" != "$repo" ] || die "$data: the data root is in the site's own clone"
  [ -z "$(git -C "$data_repo" status --porcelain)" ] || die "$data_repo has uncommitted changes"
  if [ "$data" = "$data_repo" ]; then data_rel=records; else data_rel=${data#"$data_repo"/}/records; fi
fi
rel=${site#"$repo"/}
[ -f "$rel/sitesync.json" ] || die "$site holds no sitesync.json"
# The site's name, from the manifest's first "site" key; it names the
# claims and the deployment environments.
name=$(sed -n 's/^[[:space:]]*"site"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$rel/sitesync.json" | head -n 1)
case "$name" in '' | *[!a-z0-9_-]* | -*) die "$rel/sitesync.json: no site name sitesync can use in a ref" ;; esac

# Work on the default branch's head as the remote holds it, so merges that
# landed since the last run are deployed once, as the newest commit.
git fetch --quiet --prune "$remote" \
  "refs/heads/$default:refs/remotes/$remote/$default" \
  "+refs/sitesync/claims/$name/*:refs/sitesync-fetched/$remote/claims/$name/*"
git switch --quiet -C "$default" "refs/remotes/$remote/$default"
head=$(git rev-parse HEAD)
data_head=""
site_args=()
if [ -n "$data" ]; then
  # The data repository's default branch as its remote holds it: rows merged
  # since the last run are published once, as the newest commit.
  git -C "$data_repo" fetch --quiet --prune "$data_remote" \
    "refs/heads/$data_default:refs/remotes/$data_remote/$data_default"
  git -C "$data_repo" switch --quiet -C "$data_default" "refs/remotes/$data_remote/$data_default"
  data_head=$(git -C "$data_repo" rev-parse HEAD)
  site_args=(--data "$data" --data-default-branch "$data_default" --state "$state")
  echo "reconcile: $name at $head, rows at $data_head"
  status=0
  "$sitesync" export "$rel" ${site_args[@]+"${site_args[@]}"} || status=$?
  if [ "$status" -ne 0 ]; then
    echo "reconcile: sitesync export exited $status; nothing was published or pushed" >&2
    exit "$status"
  fi
else
  echo "reconcile: $name at $head"
fi
sh -c "$build"
[ -z "$(git status --porcelain)" ] ||
  die "the build changed files git tracks; ignore SITE/dist/ and SITE/.sitesync/ in .gitignore"
if [ -n "$data" ]; then
  [ -z "$(git -C "$data_repo" status --porcelain)" ] ||
    die "the build changed files in $data_repo; build from STATE/export/ into STATE/dist/"
fi

mkdir -p "$rel/.sitesync"
empty_tree=$(git hash-object -t tree /dev/null)
gh_api() {
  gh api -H "Accept: application/vnd.github+json" "$@"
}

# The deployment for the head in the copy's environment, created when
# GitHub holds none, so a rerun keeps adding to the same one.
deployment_for() {
  local env=$1 id
  id=$(gh_api "repos/$repository/deployments?sha=$head&environment=${env//\//%2F}" --jq '.[0].id // empty')
  if [ -z "$id" ]; then
    id=$(printf '{"ref":"%s","environment":"%s","auto_merge":false,"required_contexts":[],"description":"sitesync reconcile"}' "$head" "$env" |
      gh_api --method POST "repos/$repository/deployments" --input - --jq .id)
  fi
  printf '%s\n' "$id"
}

# post_status ID STATE DESCRIPTION [ADDRESS]
post_status() {
  [ "$deployments" = github ] || return 0
  local url=""
  [ -z "${4:-}" ] || url=$(printf ',"environment_url":"%s"' "$4")
  printf '{"state":"%s","description":"%s"%s}' "$2" "$3" "$url" |
    gh_api --method POST "repos/$repository/deployments/$1/statuses" --input - > /dev/null
}

# claim_commit PARENT COPY STATE: a new commit on the empty tree, with a
# random nonce, so two machines never make the same claim object.
claim_commit() {
  local nonce
  nonce=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
  {
    printf 'sitesync claim\n\nsite: %s\ncopy: %s\ncommit: %s\n' "$name" "$2" "$head"
    [ -z "$data_head" ] || printf 'data: %s\n' "$data_head"
    printf 'state: %s\nnonce: %s\n' "$3" "$nonce"
  } | git commit-tree "$empty_tree" ${1:+-p "$1"}
}

claim_field() {
  git log -1 --format=%B "$1" | sed -n "s/^$2: //p"
}

# Push a release on top of the run's claim. A refused release only lets
# the claim stand until RECONCILE_CLAIM_SECONDS pass.
release() {
  local c
  c=$(claim_commit "$1" "$2" released)
  git push --quiet "$remote" "$c:refs/sitesync/claims/$name/$2" ||
    echo "reconcile: $2: could not release the claim; it holds this commit off for $claim_seconds seconds" >&2
}

waiting=false
deployed=""
queued=""
current=""
for copy in $copies; do
  env="$name/$copy"
  if [ -n "$data" ]; then
    # The record in the data repository decides: put it, or its absence,
    # where sitesync reads records, the state folder.
    plan_file="$state/plan-$copy.json"
    record="$state/records/$copy.json"
    mkdir -p "$state/records"
    if [ -f "$data_repo/$data_rel/$copy.json" ]; then
      cp "$data_repo/$data_rel/$copy.json" "$record"
    else
      rm -f "$record"
    fi
  else
    plan_file="$rel/.sitesync/plan-$copy.json"
    record="$rel/records/$copy.json"
  fi
  status=0
  "$sitesync" plan "$rel" --copy "$copy" --adapters "$adapters" ${site_args[@]+"${site_args[@]}"} \
    --out "$plan_file" --detailed-exitcode || status=$?
  case "$status" in
    0)
      echo "reconcile: $copy shows $head's build"
      current="${current:+$current }$copy"
      continue
      ;;
    3) ;;
    4)
      if [ "$deployments" = github ]; then
        id=$(deployment_for "$env")
        post_status "$id" queued "needs an agent session"
      fi
      echo "reconcile: $copy needs an agent session; carry out the work order above with the sitesync-agent-step skill. Nothing was pushed for $copy." >&2
      queued="${queued:+$queued }$copy"
      waiting=true
      continue
      ;;
    *)
      echo "reconcile: sitesync plan exited $status for $copy; nothing was published or pushed" >&2
      exit "$status"
      ;;
  esac

  # Claim the copy for this commit. The parent is the claim this run
  # fetched, so the push is refused when another run claimed since.
  parent=$(git rev-parse --verify --quiet "refs/sitesync-fetched/$remote/claims/$name/$copy" || true)
  if [ -n "$parent" ] && [ "$(claim_field "$parent" state)" = claimed ] &&
    [ "$(claim_field "$parent" commit)" = "$head" ] &&
    [ "$(claim_field "$parent" data)" = "$data_head" ]; then
    age=$(($(date +%s) - $(git log -1 --format=%ct "$parent")))
    if [ "$age" -lt "$claim_seconds" ]; then
      die "$copy: another run claimed $head ${age}s ago and has not released it; nothing was published"
    fi
  fi
  claim=$(claim_commit "$parent" "$copy" claimed)
  git push --quiet "$remote" "$claim:refs/sitesync/claims/$name/$copy" ||
    die "$copy: another run claimed the copy after this run started; nothing was published"

  id=""
  if [ "$deployments" = github ]; then
    id=$(deployment_for "$env")
    post_status "$id" queued "sitesync reconcile claimed $copy"
    post_status "$id" in_progress "sitesync apply"
  fi
  status=0
  "$sitesync" apply "$rel" "$plan_file" --adapters "$adapters" ${site_args[@]+"${site_args[@]}"} \
    --default-branch "$default" || status=$?
  if [ "$status" -eq 4 ]; then
    # The claim stays, so no other run publishes while an agent works.
    post_status "$id" queued "needs an agent session"
    echo "reconcile: $copy needs an agent session to publish; carry out the work order above with the sitesync-agent-step skill. Nothing was pushed for $copy." >&2
    queued="${queued:+$queued }$copy"
    waiting=true
    continue
  fi
  if [ "$status" -ne 0 ]; then
    post_status "$id" error "sitesync apply exited $status"
    release "$claim" "$copy"
    echo "reconcile: sitesync apply exited $status for $copy; no record was pushed" >&2
    exit "$status"
  fi

  message="🍱 chore(site): record the $copy copy of $name"
  if [ -n "$data" ]; then
    # The record goes to the data repository, never to the code repository.
    [ -f "$record" ] || die "$copy: apply wrote no record in $state/records"
    mkdir -p "$data_repo/$data_rel"
    cp "$record" "$data_repo/$data_rel/$copy.json"
    git -C "$data_repo" add -- "$data_rel/$copy.json"
    if ! git -C "$data_repo" diff --cached --quiet; then
      git -C "$data_repo" commit --quiet -m "$message"
    fi
    pushed=true
    git -C "$data_repo" push --quiet "$data_remote" "HEAD:refs/heads/$data_default" || pushed=false
  else
    git add -- "$record"
    if ! git diff --cached --quiet; then
      git commit --quiet -m "$message"
    fi
    pushed=true
    git push --quiet "$remote" "HEAD:refs/heads/$default" || pushed=false
  fi
  if [ "$pushed" = false ]; then
    post_status "$id" error "the record could not be pushed; the next run records the copy"
    release "$claim" "$copy"
    die "$copy: the push of the record was refused; a newer commit landed, and the next run deploys it"
  fi
  address=""
  # GitHub shows a status's address to every reader of the repository, so
  # with RECONCILE_ADDRESSES=none, as for a site with data, it sends none.
  [ "$addresses" = none ] || address=$(sed -n 's/.*"address":"\([^"]*\)".*/\1/p' "$record")
  post_status "$id" success "sitesync deployed $head" "$address"
  deployed="${deployed:+$deployed }$copy"
  release "$claim" "$copy"
  if [ -n "$data" ]; then
    echo "reconcile: $copy shows $head's build; its record is on $data_default in the data repository"
  else
    echo "reconcile: $copy shows $head's build; its record is on $default"
  fi
done

# The run's last line tells a deployed copy from a queued one.
echo "reconcile: deployed: ${deployed:-none}; queued: ${queued:-none}; current: ${current:-none}"
if [ "$waiting" = true ]; then
  exit 4
fi
