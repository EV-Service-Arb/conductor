#!/usr/bin/env bash
# queries-cache-sync <state>: prod's queries cache and the conductor's files in <state> (panel.db, queries_history.db)
# each given every version of an answer the other holds and it lacks, a gop one with its node, by `panel queries-cache`
# at both ends: prod's over ssh (PROD_SSH) and kubectl exec in its pod, as `panel migrate` is run there; here
# PANEL_BIN's (docs/LOCAL.md, Prod's data). Every version is kept at both ends and the latest served.
set -euo pipefail
: "${PROD_SSH:?PROD_SSH: the host prod runs on, as in ~/.ssh/config (the flake sets it)}"
state="${1:?queries-cache-sync <state>: the dir holding panel.db and queries_history.db}"
panel="${PANEL_BIN:?PANEL_BIN: a conductor binary that opens <state>/panel.db}"
[ -e "$state/panel.db" ] || { echo "queries-cache-sync: no $state/panel.db" >&2; exit 66; }
here() {
	# the caller's environment is not this conductor's: a production one would ask for the deploy's variables
	env -i PATH="$PATH" PANEL_DB_PATH="$state/panel.db" PANEL_HISTORY_DB_PATH="$state/queries_history.db" RUST_LOG=warn "$panel" queries-cache "$@"
}
prod() {
	ssh -o BatchMode=yes "$PROD_SSH" "sudo -n k3s kubectl -n service-arb exec -i deploy/conductor -c conductor -- /bin/panel --config /etc/settings/sa_conductor.json queries-cache $*"
}
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
here index | LC_ALL=C sort >"$work/here"
prod index | LC_ALL=C sort >"$work/prod"
here export --except "$work/prod" >"$work/to-prod"
[ ! -s "$work/to-prod" ] || prod import <"$work/to-prod"
if [ -n "$(LC_ALL=C comm -13 "$work/here" "$work/prod")" ]; then
	prod export --except /dev/stdin <"$work/here" >"$work/from-prod"
	here import <"$work/from-prod"
else
	: >"$work/from-prod"
fi
echo "queries-cache-sync: prod took $(wc -l <"$work/to-prod") versions of answers from $state, and gave it $(wc -l <"$work/from-prod")" >&2
