# shellcheck shell=bash
# Shared by the live-ids and fixtures tasks: where the live-id list lives,
# what a real host id looks like, and what counts as a fake one.
# docs/security.md describes the four checks that use it.

# The person's list of ids seen on their own accounts. It lives outside every
# repository.
live_ids_file() {
  printf '%s\n' "${XDG_CONFIG_HOME:-$HOME/.config}/sitesync/live-ids.txt"
}

# Print the ids in list file $1, one per line. `#` starts a comment, blank
# space is dropped, and an id shorter than 8 characters is ignored so that a
# stray short line cannot match every file.
live_ids_read() {
  sed -e 's/#.*//' -e 's/[[:space:]]//g' "$1" | awk 'length >= 8' | sort -u
}

# Print every value on stdin that has the shape of a real host id, one per
# line:
#   - a Claude artifact slug: 22 letters and digits holding an upper-case
#     letter, a lower-case letter and a digit, or any 22-character or UUID
#     token after `claude.ai/artifact/`;
#   - a ChatGPT Sites project or version id: `appg` and three letters, `_`,
#     then 24 or more lower-case letters and digits;
#   - a host under `chatgpt.site`.
# GitHub Pages addresses are public by design and are not a shape.
real_id_shapes() {
  local text
  text=$(cat)
  {
    printf '%s\n' "$text" | grep -aoE '[A-Za-z0-9]+' |
      grep -E '^[A-Za-z0-9]{22}$' | grep '[A-Z]' | grep '[a-z]' | grep '[0-9]' || true
    printf '%s\n' "$text" | grep -aoE 'claude\.ai/artifact/[A-Za-z0-9-]+' | sed 's#.*/##' |
      grep -E '^[A-Za-z0-9]{22}$|^[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}$' || true
    printf '%s\n' "$text" | grep -aoE 'appg[a-z]{3}_[a-z0-9]{24,}' || true
    printf '%s\n' "$text" | grep -aoE '[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.chatgpt\.site' || true
  } | sort -u
}

# Print the ids that JSON file $1 holds under the keys the Claude and ChatGPT
# adapters read: slug, version, base_version, host_id, project_id,
# version_id, deployment_id, and the id of a Site, version or deployment. A
# value counts only when it has the form that key's ids take. With a second
# argument `record`, also print every string under host_id or address,
# whatever its shape. keyed-ids.pl beside this file lists the forms.
keyed_ids() {
  local lib
  lib=$(dirname "${BASH_SOURCE[0]}")
  if [[ ${2:-} == record ]]; then
    perl "$lib/keyed-ids.pl" --record "$1"
  else
    perl "$lib/keyed-ids.pl" "$1"
  fi
}

# Drop GitHub Pages addresses and host ids from the ids on stdin: they are
# public by design.
drop_pages_ids() {
  grep -vE '\.github\.io(/|$)|:gh-pages:' || true
}

# The exact fake ids in allowlist file $1: every line that is not blank, a
# comment or a `path:` line.
fake_ids_read() {
  [[ -f $1 ]] || return 0
  sed -e 's/#.*//' -e 's/[[:space:]]//g' "$1" | grep -v '^path:' | grep -v '^$' || true
}

# The path globs in allowlist file $1 whose files the shape check skips.
fake_paths_read() {
  [[ -f $1 ]] || return 0
  sed -n 's/^path:[[:space:]]*//p' "$1"
}

# Succeed when id $1 is fake: it says so in its own text (`fake`, an
# `example` label, an all-zero UUID prefix) or allowlist file $2 lists it.
is_fake() {
  local id=$1 allow=${2:-}
  case "$id" in
    *fake* | *FAKE* | *Fake* | 00000000-*) return 0 ;;
  esac
  [[ ".$id." == *.example.* ]] && return 0
  [[ -n $allow ]] && fake_ids_read "$allow" | grep -qxF -- "$id"
}

# Eighteen decimal digits that depend only on $1.
digits_for() {
  printf '%s' "$1" | shasum -a 256 | cut -c1-18 | tr 'abcdef' '012345'
}

# A stable fake id for real id $1 that keeps its form where a parser may
# check it.
fake_for() {
  local id=$1 d
  d=$(digits_for "$id")
  if [[ $id =~ ^[A-Za-z0-9]{22}$ ]]; then
    printf 'fake%s\n' "$d"
  elif [[ $id =~ ^[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}$ ]]; then
    printf '00000000-0000-4000-8000-%s\n' "${d:0:12}"
  elif [[ $id =~ ^appg[a-z]{3}_ ]]; then
    printf '%s_fake%s\n' "${id%%_*}" "${d:0:8}"
  elif [[ $id == *.chatgpt.site ]]; then
    printf 'fake-site-%s.example.chatgpt.site\n' "${d:0:8}"
  else
    printf 'fake-id-%s\n' "${d:0:8}"
  fi
}
