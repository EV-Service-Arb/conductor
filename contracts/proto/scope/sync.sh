#!/usr/bin/env bash
# Re-vendors the banking scope protos the conductor calls at one commit of EV-Main/banking and records it in REV.
set -euo pipefail
rev="${1:?usage: sync.sh <commit of EV-Main/banking>}"
dir="$(cd "$(dirname "$0")" && pwd)"
for f in ledger mandates service_auth; do
	gh api -H 'Accept: application/vnd.github.raw' \
		"repos/EV-Main/banking/contents/contracts/proto/scope/v1/$f.proto?ref=$rev" >"$dir/v1/$f.proto"
done
gh api "repos/EV-Main/banking/commits/$rev" --jq .sha >"$dir/REV"
