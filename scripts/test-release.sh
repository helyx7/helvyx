#!/usr/bin/env bash
# release.sh in a temporary repository, with a false gh and a false gpg: each refusal, then the successes.
# No network, no real tag, no real signature. Needs jq (the --jq filter of the script is really run).
#   bash scripts/test-release.sh
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)/release.sh
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
export GIT_CONFIG_GLOBAL="$T/gitconfig" GIT_CONFIG_NOSYSTEM=1 T
mkdir -p "$T/bin" "$T/repo/scripts"

# Answers from $T/github.json, and refuses anything that is not one read of the GraphQL API.
cat > "$T/bin/gh" <<'GH'
#!/usr/bin/env bash
[ ! -e "$T/offline" ] || { echo "error connecting to api.github.com" >&2; exit 1; }
[ "$1 $2" = "api graphql" ] || exit 9
case "$*" in *mutation*|*"-X"*|*"--method"*) exit 9 ;; esac
while [ $# -gt 0 ]; do [ "$1" != --jq ] || filter=$2; shift; done
exec jq -r "$filter" "$T/github.json"
GH
cat > "$T/bin/gpg" <<'GPG'
#!/bin/sh
cat > /dev/null
echo '[GNUPG:] SIG_CREATED ' >&2
printf -- '-----BEGIN PGP SIGNATURE-----\nfalse\n-----END PGP SIGNATURE-----\n'
GPG
chmod +x "$T/bin/gh" "$T/bin/gpg"
git config --file "$GIT_CONFIG_GLOBAL" user.name t
git config --file "$GIT_CONFIG_GLOBAL" user.email t@example.invalid
git config --file "$GIT_CONFIG_GLOBAL" user.signingkey false
git config --file "$GIT_CONFIG_GLOBAL" gpg.program "$T/bin/gpg"

cd "$T/repo"
git init -q -b main
cp "$src" scripts/release.sh
echo 0.5.0.1 > VERSION
changelog() { # version, text, kind given as the reason ("" for none)
  local why="**Version**: ${3-BUILD}, a test."; [ -n "$2" ] && [ -n "${3-BUILD}" ] || why=''
  printf '# Changes\n\n## [%s] - 2026-01-02\n\n%s\n\n%s\n\n## [0.5.0.1] - 2026-01-01\n\n**Version**: BUILD, old.\n\n- Old (#7).\n' "$1" "$why" "$2" > CHANGELOG.md
}
changelog 0.5.0.2 '- New (#12).'
git add -A; git commit -q -m start; git tag start

# The false GitHub: commit of main, state of its checks (null: none), open pull requests, milestones.
github() { # commit, state, "numbers", milestones
  jq -n --arg oid "$1" --argjson state "$2" --argjson open "[$3]" --argjson milestones "${4:-[]}" '{data: {repository: {
    ref: {target: {oid: $oid, statusCheckRollup: (if $state then {state: $state} else null end)}},
    pullRequests: {nodes: ($open | map({number: .}))}, milestones: {nodes: $milestones}}}}' > "$T/github.json"
}
fresh() {
  git checkout -q -f main; git reset -q --hard start; git clean -fdq
  git tag -l 'v*' | xargs -r git tag -d > /dev/null
  rm -f "$T/offline"
  github "$(git rev-parse HEAD)" '"SUCCESS"' ''
}
run() { rc=0; PATH="$T/bin:$PATH" bash scripts/release.sh "${1:-build}" > "$T/out" 2>&1 || rc=$?; }
fail() { echo "FAIL $1"; cat "$T/out"; exit 1; }
refused() { # label, words of the message
  local head version; head=$(git rev-parse HEAD); version=$(cat VERSION)
  run
  [ "$rc" = 1 ] || fail "$1: code $rc"
  [ "$(wc -l < "$T/out")" = 1 ] && grep -qF -- "$2" "$T/out" || fail "$1: one sentence with « $2 »"
  [ "$(git rev-parse HEAD) $(cat VERSION) $(git tag -l 'v*')" = "$head $version " ] || fail "$1: something was written"
  echo "ok   refused: $1"
}
released() { # label, version, kind
  run "${3:-build}"
  [ "$rc" = 0 ] && [ "$(cat VERSION)" = "$2" ] && [ "$(git log -1 --format=%s)" = "release: v$2" ] \
    && [ "$(git rev-parse "v$2^{commit}")" = "$(git rev-parse HEAD)" ] && [[ "$(git cat-file tag "v$2")" = *SIGNATURE* ]] || fail "$1"
  echo "ok   released: $1"
}
commit() { git commit -q -am "$1"; github "$(git rev-parse HEAD)" '"SUCCESS"' "${2:-}" "${3:-[]}"; }

fresh; git checkout -q -b other; refused "another branch" "« other »"
fresh; git checkout -q --detach; refused "a detached commit" "un commit détaché"
fresh; git commit -q --allow-empty -m more; refused "main ahead of GitHub" "même commit que sur GitHub"
fresh; github 0123456789012345678901234567890123456789 '"SUCCESS"' ''; refused "main behind GitHub" "même commit que sur GitHub"
fresh; changelog 0.5.0.3 x; commit c; refused "no section for the version" "« ## [0.5.0.2] »"
fresh; changelog 0.5.0.20 x; commit c; refused "a section for a longer number" "« ## [0.5.0.2] »"
fresh; changelog 0.5.0.2 ''; commit c; refused "an empty section" "« ## [0.5.0.2] »"
for state in '"PENDING"' '"EXPECTED"' '"FAILURE"' '"ERROR"' null; do
  fresh; github "$(git rev-parse HEAD)" "$state" ''; refused "checks: $state" "tous finis et verts"
done
fresh; github "$(git rev-parse HEAD)" '"SUCCESS"' '3, 12'; refused "an open pull request in the section" "la PR #12 "
fresh; changelog 0.5.0.2 '- See https://github.com/o/r/pull/45'; commit c 45; refused "the same, by its address" "la PR #45 "
for title in v0.5.0.2 "Version 0.5.0.2"; do
  fresh; github "$(git rev-parse HEAD)" '"SUCCESS"' 31 "[{\"title\": \"$title\", \"description\": \"Parts:\\n- #30\\n- #31\"}]"
  refused "an open pull request in the milestone « $title »" "la PR #31 "
done
fresh; changelog 0.5.0.2 '- New.' ''; commit c; refused "no reason for the number" "ne dit pas pourquoi"
fresh; changelog 0.5.0.2 '- New.' MINOR; commit c; refused "the reason of another number" "« **Version**: BUILD, la raison »"
fresh; echo 1.0.0.0 > VERSION; commit c; refused "a version 1" "le premier chiffre reste 0"
fresh; echo 0.5.0.3 > VERSION; git tag v0.5.0.1; commit c; run
[ "$rc" = 1 ] && grep -q "la dernière version publiée est v0.5.0.1" "$T/out" && [ "$(git tag -l 'v*')" = v0.5.0.1 ] || fail "a jump"
echo "ok   refused: VERSION is not the last version"
for kind in major fix feature big ''; do rc=0; bash scripts/release.sh "$kind" > "$T/out" 2>&1 || rc=$?; [ "$rc" = 2 ] || fail "kind « $kind »"; done
echo "ok   refused: any other kind"
fresh; touch "$T/offline"; run
[ "$rc" = 1 ] && grep -q "GitHub n'a pas répondu" "$T/out" && [ -z "$(git tag -l 'v*')" ] || fail "no network"
echo "ok   refused: no network"
fresh; echo x >> VERSION; refused "a tree that is not clean" "arbre de travail non propre"
fresh; git tag v0.5.0.2; run; [ "$rc" = 1 ] && grep -q "existe déjà" "$T/out" || fail "a tag that exists"
echo "ok   refused: a tag that exists"

fresh; released "everything ready" 0.5.0.2
# Open, but not part of this version: another number, an old section, another milestone, a milestone without a text.
fresh; github "$(git rev-parse HEAD)" '"SUCCESS"' '1, 2, 7, 99, 123' '[{"title": "v0.5.0.20", "description": "#99"}, {"title": "v0.5.0.2", "description": null}]'
released "open pull requests of other versions" 0.5.0.2
fresh; changelog 0.5.1.0 '- New.' PATCH; commit c; released "a repair" 0.5.1.0 patch
fresh; changelog 0.6.0.0 '- New.' MINOR; commit c; released "a feature" 0.6.0.0 minor
fresh; echo 0.9.3.4 > VERSION; git tag v0.9.3.4; git tag v0.5.0.1; changelog 0.10.0.0 '- New.' MINOR; commit c; released "0.10 after 0.9" 0.10.0.0 minor
