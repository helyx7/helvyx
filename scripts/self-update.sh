#!/usr/bin/env bash
# Mise à jour automatique du serveur (root, CT `<CT>`) : installe le dernier tag v*
# signé par une clé de /etc/helvyx/allowed_signers, et revient à l'ancienne
# version si le service ne répond plus. Rien n'est compilé ni exécuté avant que
# la signature soit vérifiée. La compilation se fait sans droits (compte
# helvyx-build) ; root ne fait que vérifier, copier et installer. Installé hors du
# dépôt (/usr/local/lib/helvyx/).
set -euo pipefail
# Every file this script creates is root-only unless it says otherwise.
umask 077

repo=/root/helvyx
bin=/usr/local/bin/helvyx
secrets=/srv/helvyx/secrets
lib=/usr/local/lib/helvyx
state=/var/lib/helvyx-update
unit=/etc/systemd/system/helvyx.service
signers=/etc/helvyx/allowed_signers
# Compte sans droits qui compile le tag (dépendances et build.rs exécutent du code).
# Son dossier : toolchain Rust (rustup), cache cargo, dossier de build, copie du tag.
build_home=/var/lib/helvyx-build
build_path=$build_home/cargo/bin:/usr/bin:/bin
builder=(runuser -u helvyx-build --)
# Lu par le hub (« Mise à jour automatique » dans helvyx doctor et /api/health).
# Dans le dossier root de l'état, jamais dans le dossier des données (écrit par
# le compte helvyx : un lien symbolique posé là ferait écrire root n'importe où).
status="$state/status.json"

# Résultat de cette exécution : ok, uptodate, no_tag, refused ou failed.
outcome=failed
message="arrêt inattendu"
version=""
write_status() {
  local tmp text
  mkdir -p -m 711 "$state"
  tmp=$(mktemp "$state/status.XXXXXX")
  text=$(printf '%s' "$message" | tr -d '"\\\n')
  printf '{"at":"%s","result":"%s","version":"%s","message":"%s"}\n' \
    "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$outcome" "$version" "$text" > "$tmp"
  chmod 644 "$tmp"
  mv -f "$tmp" "$status"
}
trap 'write_status || true' EXIT
# Une seule exécution à la fois (timer et lancement à la main ne se croisent pas).
mkdir -p -m 711 "$state"
exec 9>"$state/lock"
flock 9

cd "$repo"
[ -s "$signers" ] || {
  outcome=refused; message="aucune clé de confiance (allowed_signers absent)"
  echo "!! $signers absent : aucune mise à jour sans clé de confiance" >&2; exit 1
}
git fetch -q --force --tags origin
tag=$(git tag -l 'v[0-9]*.[0-9]*.[0-9]*.[0-9]*' --sort=-v:refname | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$' | head -1)
[ -n "$tag" ] || { outcome=no_tag; message="aucun tag v* publié"; echo "aucun tag v* : rien à installer" >&2; exit 0; }
version=$tag
# L'objet du tag est lu une fois, vérifié, puis c'est lui qui donne le commit : le nom
# du tag peut être déplacé entre deux commandes, pas l'objet vérifié.
tag_obj=$(git rev-parse "refs/tags/$tag")
git -c gpg.ssh.allowedSignersFile="$signers" verify-tag "$tag_obj" >/dev/null 2>&1 \
  || {
    outcome=refused; message="signature absente ou inconnue pour $tag"
    echo "!! $tag : signature absente ou inconnue, mise à jour refusée" >&2; exit 1
  }
# La signature couvre le nom écrit dans l'objet, pas la référence : sans ce contrôle, un
# ancien tag signé republié sous un nom plus récent ferait revenir le serveur en arrière.
signed_name=$(git cat-file tag "$tag_obj" | sed -n '/^$/q; s/^tag //p')
[ "$signed_name" = "$tag" ] || {
  outcome=refused; message="$tag contient un autre tag signé ($signed_name)"
  echo "!! $tag : l'objet signé s'appelle $signed_name, mise à jour refusée" >&2; exit 1
}
head=$(git rev-parse "$tag_obj^{commit}")
[ "$(cat "$state/deployed" 2>/dev/null || true)" = "$head" ] && { outcome=uptodate; message="déjà à jour"; exit 0; }
# Une version qui a déjà échoué n'est pas retentée ; supprimer $state/failed pour forcer.
[ "$(cat "$state/failed" 2>/dev/null || true)" = "$head" ] && { message="$tag a déjà échoué : non retentée"; exit 0; }

git checkout -q --detach "$head"
# Compiler avant de toucher au service : un échec ici ne change rien. La compilation
# part d'une copie du tag (git archive) et tourne sous helvyx-build : jamais dans le
# dépôt root, et ce compte n'écrit ni dans /usr/local, ni dans /srv/helvyx.
# Hardlinks: without protected_hardlinks, the build account could link a file it can
# read into its own tree, then have root act on it. Warn when it is off.
[ "$(cat /proc/sys/fs/protected_hardlinks 2>/dev/null || echo 0)" = 1 ] \
  || echo "!! fs.protected_hardlinks n'est pas à 1 : mettre sysctl fs.protected_hardlinks=1 (docs/exploitation/SERVER.md)" >&2
# L'archive est écrite et lue par root ; le compte de build n'a que la copie extraite.
arch="$state/source.tar"
git archive "$head" > "$arch"
links=$(tar -tvf "$arch" | grep -c '^[lh]' || true)
[ "$links" = 0 ] || { echo "!! le tag $tag contient des liens symboliques ou physiques : refusé" >&2; exit 1; }
src="$build_home/src"
rm -rf "$src"; mkdir -p -m 755 "$src"
tar --no-same-owner -x -C "$src" -f "$arch"
rm -f "$arch"
chmod -R go+rX "$src"
"${builder[@]}" env -i HOME="$build_home" PATH="$build_path" \
  CARGO_HOME="$build_home/cargo" RUSTUP_HOME="$build_home/rustup" CARGO_TARGET_DIR="$build_home/target" \
  sh -c 'cd "$1" && cargo build --release --locked -p helvyx-cli' sh "$src"
# Un build.rs peut laisser un processus en arrière-plan qui réécrit le binaire : on le
# tue avant de lire le résultat.
pkill -KILL -u helvyx-build 2>/dev/null || true
built="$build_home/target/release/helvyx"
# Root copies this file: refuse anything that is not a plain file at that exact path.
[ -f "$built" ] && [ "$(realpath -e -- "$built")" = "$built" ] \
  || { echo "!! binaire introuvable ou lien symbolique après compilation" >&2; exit 1; }
# Copie dans le dossier root de l'état : c'est cette copie, vérifiée, qui est installée.
staged="$state/helvyx.build"
rm -f "$staged"
cp --no-dereference -- "$built" "$staged"
[ -f "$staged" ] && [ ! -L "$staged" ] \
  || { echo "!! copie du binaire refusée" >&2; exit 1; }

# 711: the hub can open status.json by name, nobody can list the DB copies inside.
mkdir -p -m 711 "$state"
chmod 711 "$state"
cp -p "$bin" "$state/helvyx.previous"
cp -p "$unit" "$state/helvyx.service.previous"
systemctl stop helvyx
rm -f "$state/helvyx.dump"
# As the helvyx account, like the hub: PostgreSQL may identify it by its system user.
dump() { (. "$lib/pg-env.sh" && pg_env_load "$secrets" && runuser -u helvyx -- pg_dump --format=custom --no-password); }
dump > "$state/helvyx.dump" || { systemctl start helvyx; exit 1; }

healthy() {
  for _ in $(seq 30); do
    curl -fsS -m 3 http://127.0.0.1:8787/healthz >/dev/null 2>&1 && return 0
    sleep 2
  done
  return 1
}

if HELVYX_PREBUILT_BIN="$staged" ./scripts/install.sh system && healthy; then
  echo "$head" > "$state/deployed"
  outcome=ok; message="mise à jour installée"
  echo "helvyx mis à jour : $tag ($head)"
  exit 0
fi

outcome=failed; message="$tag en échec, retour à la version précédente"
echo "!! mise à jour $head en échec, retour à la version précédente" >&2
echo "$head" > "$state/failed"
systemctl stop helvyx
install -m755 "$state/helvyx.previous" "$bin"
install -m644 "$state/helvyx.service.previous" "$unit"
systemctl daemon-reload
# Garder la base en échec : elle peut contenir des saisies faites entre-temps.
dump > "$state/helvyx.failed.dump" || echo "!! copie de la base en échec impossible" >&2
# La base revient aussi : l'ancien binaire refuse une migration qu'il ne connaît pas.
if ! HELVYX_SECRETS_DIR="$secrets" runuser -u helvyx -- bash "$lib/restore-db.sh" - < "$state/helvyx.dump"; then
  message="$message ; base NON restaurée, copie : $state/helvyx.dump"
  echo "!! base non restaurée : $state/helvyx.dump" >&2
fi
systemctl start helvyx
exit 1
