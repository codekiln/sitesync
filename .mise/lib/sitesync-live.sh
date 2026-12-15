# Run sitesync-live from this checkout's source, then add the private ids its
# state folder holds to the live-id list. Sourced by the adapters:, demo: and
# live: tasks.
# shellcheck shell=bash

sitesync_live() {
  local status=0
  cargo run --release --locked --quiet -p sitesync-live --bin sitesync-live -- "$@" || status=$?
  local state="${XDG_STATE_HOME:-$HOME/.local/state}/sitesync"
  if [[ -d $state ]]; then
    mise run --quiet live-ids:add "$state" >/dev/null
  fi
  return "$status"
}
