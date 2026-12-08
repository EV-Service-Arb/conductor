#!/usr/bin/env bash
# The plugin as the directory takes it: plugin/, with playbook's skill as skills/playbook.
set -euo pipefail
[ $# -eq 2 ] || { echo "usage: $0 <playbook-checkout> <out-dir>" >&2; exit 2; }
skill="$1/plugin/skills/service-arb"
out="$2"
src="$(dirname "$(realpath "$0")")/../plugin"

[ -f "$skill/SKILL.md" ] || { echo "$skill/SKILL.md: missing" >&2; exit 1; }
[ ! -e "$out" ] || [ -z "$(ls -A "$out")" ] || { echo "$out: not empty" >&2; exit 1; }
[ ! -e "$src/skills/playbook" ] || { echo "$src/skills/playbook: playbook's, not this repo's" >&2; exit 1; }

mkdir -p "$out"
cp -rT "$src" "$out"
cp -rT "$skill" "$out/skills/playbook"
cp "$src/../frontend/public/icon-512.png" "$out/.claude-plugin/icon.png"
grep -qx 'name: service-arb' "$out/skills/playbook/SKILL.md" || { echo "$skill/SKILL.md: no 'name: service-arb' to rename" >&2; exit 1; }
sed -i '0,/^name: service-arb$/s//name: playbook/' "$out/skills/playbook/SKILL.md"

for f in .claude-plugin/plugin.json .claude-plugin/icon.png .mcp.json README.md skills/service-arb/SKILL.md; do
	[ -f "$out/$f" ] || { echo "$out/$f: missing" >&2; exit 1; }
done
bad="$(find "$out" -type l -o -type f -size +255k)"
[ -z "$bad" ] || { echo "symlinks or files past 256 KiB: $bad" >&2; exit 1; }
