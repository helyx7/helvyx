#!/usr/bin/env bash
# Publie une version : scripts/release.sh minor|patch|build
# Bump du fichier VERSION (voir docs/guides/VERSIONS.md), commit « release: vX.Y.Z.W », tag
# annoté signé « v0.Y.Z.W ». Ne pousse jamais : affiche la commande à lancer.
# S'arrête si la version n'est pas prête sur GitHub (lu avec gh, jamais modifié).
set -euo pipefail

kind=${1:-}
case "$kind" in
  minor|patch|build) ;;
  *) echo "usage: $0 minor|patch|build" >&2; exit 2 ;;
esac

cd "$(dirname "$0")/.."
stop() { echo "!! $1" >&2; exit 1; }

branch=$(git branch --show-current)
[ "$branch" = main ] || stop "une version part de main, pas de « ${branch:-un commit détaché} »"
[ -z "$(git status --porcelain)" ] || { echo "!! arbre de travail non propre : commit ou stash d'abord" >&2; exit 1; }
git config --get user.signingkey >/dev/null || { echo "!! pas de clé de signature : git config user.signingkey" >&2; exit 1; }

current=$(tr -d '[:space:]' < VERSION)
IFS=. read -r major minor patch build <<< "$current"
[[ "$major.$minor.$patch.$build" =~ ^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$ ]] \
  || { echo "!! VERSION invalide : $current" >&2; exit 1; }

[ "$major" = 0 ] || stop "VERSION = $current : la version 1.0 n'est pas décidée, le premier chiffre reste 0"

# Un seul pas, sur un seul chiffre ; ceux de droite reviennent à zéro.
case "$kind" in
  build) build=$((build + 1)) ;;
  patch) patch=$((patch + 1)); build=0 ;;
  minor) minor=$((minor + 1)); patch=0; build=0 ;;
esac
next="$major.$minor.$patch.$build"
tag="v$next"

git rev-parse -q --verify "refs/tags/$tag" >/dev/null && { echo "!! le tag $tag existe déjà" >&2; exit 1; }
last=$(git tag -l 'v[0-9]*.[0-9]*.[0-9]*.[0-9]*' --sort=-v:refname | head -n 1)
[ -z "$last" ] || [ "$last" = "v$current" ] || stop "VERSION = $current, mais la dernière version publiée est $last"

# Le texte de la version dans CHANGELOG.md, sans son titre.
section=$(awk -v title="## [$next]" '/^## /{on = index($0, title) == 1; next} on' CHANGELOG.md)
[[ "$section" =~ [^[:space:]] ]] || stop "CHANGELOG.md n'a pas de section « ## [$next] » remplie"
grep -qE "^\*\*Version\*\*: ${kind^^}, .+" <<< "$section" \
  || stop "la section « ## [$next] » ne dit pas pourquoi ce chiffre monte : « **Version**: ${kind^^}, la raison »"

# Une seule lecture de GitHub : commit de main, état de ses contrôles, PR ouvertes, texte du jalon de la version.
# shortcut: 100 PR ouvertes et 100 jalons au plus, paginer si le dépôt en a davantage.
# shellcheck disable=SC2016 # $owner et $name sont des variables GraphQL
github=$(gh api graphql -F owner='{owner}' -F name='{repo}' -f query='
  query($owner: String!, $name: String!) { repository(owner: $owner, name: $name) {
    ref(qualifiedName: "refs/heads/main") { target { oid ... on Commit { statusCheckRollup { state } } } }
    pullRequests(states: OPEN, last: 100) { nodes { number } }
    milestones(last: 100) { nodes { title description } }
  } }' --jq '.data.repository
    | .ref.target.oid, ([.pullRequests.nodes[].number | tostring] | join(" ")), (.ref.target.statusCheckRollup.state // "aucun"),
      (.milestones.nodes[] | select(.title | test("(^|[^0-9.])v?'"${next//./\\\\.}"'($|[^0-9.])")) | .title, (.description // ""))') \
  || stop "GitHub n'a pas répondu (réseau, ou « gh auth login ») : impossible de vérifier la version"
{ read -r remote; read -r open; read -r checks; milestone=$(cat); } <<< "$github"

[ "$(git rev-parse HEAD)" = "$remote" ] \
  || stop "main n'est pas au même commit que sur GitHub : « git pull --ff-only », ou pousse tes commits et attends les contrôles"
[ "$checks" = SUCCESS ] || stop "les contrôles de ce commit sur GitHub ne sont pas tous finis et verts (état : $checks)"
for pr in $open; do
  grep -qE "(#|/pull/)$pr([^0-9]|\$)" <<< "$section"$'\n'"$milestone" \
    && stop "la PR #$pr fait partie de $tag mais elle est encore ouverte"
done

printf '%s\n' "$next" > VERSION
git add VERSION
git commit -q -m "release: $tag"
git tag -s -m "Helvyx $tag" "$tag"

echo "Version $current -> $next, commit et tag $tag créés (rien n'est poussé)."
echo "Pour publier :  git push origin HEAD $tag"
