# Connecter un téléphone (Android / iPhone)

Trois choses, une seule fois :

1. **sur l'ordinateur** : obtenir une URL `https` et un sujet ntfy ;
2. **sur le téléphone** : installer trois applications (Tailscale, ntfy, Chrome) ;
3. **vérifier** : `helvyx doctor` doit afficher la ligne « Téléphone Android » en vert.

Le téléphone ne se connecte **jamais** directement au port 8787/8788 : il passe par
Tailscale (ou par un domaine HTTPS). C'est ce qui donne un certificat valide et
permet d'installer la PWA.

Helvyx s'installe comme une **PWA plein écran** depuis Chrome : c'est
l'application Android pour le moment, pas un APK distinct. L'en-tête et la
navigation restent fixes; seuls les contenus longs (listes et documents)
défilent dans la zone de travail.

> Port : les exemples utilisent `8787`. Si ton `config.toml` dit autre chose
> (`grep '^port' ~/.config/helvyx/config.toml`), remplace partout.

---

## Partie 1 — sur l'ordinateur (ou le Raspberry Pi)

> Déploiement actuel (Proxmox, CT `<CT>`) : Tailscale tourne sur l'**hôte
> Proxmox**, pas dans le conteneur, et l'URL est `https://<machine>.<tailnet>.ts.net`.
> La commande `serve` et la config sont dans `docs/exploitation/REMOTE-ACCESS.md`
> (« Configuration actuelle »). Les étapes 1.1 ci-dessous valent quand Helvyx et
> Tailscale sont sur la même machine.

### 1.1 Obtenir HTTPS avec Tailscale (recommandé, gratuit, 5 minutes)

```bash
curl -fsSL https://tailscale.com/install.sh | sh
sudo tailscale up
sudo tailscale serve --bg 8787
```

La dernière commande affiche une URL du type :

```
https://helvyx.ton-tailnet.ts.net
```

Déclare-la comme adresse officielle dans `~/.config/helvyx/config.toml` :

```toml
[server]
base_url = "https://helvyx.ton-tailnet.ts.net"
secure_cookies = true
```

Puis redémarre :

```bash
systemctl --user restart helvyx        # poste de bureau
sudo systemctl restart helvyx          # Raspberry Pi (service système)
```

Vérifie depuis l'ordinateur :

```bash
curl -fsS https://helvyx.ton-tailnet.ts.net/healthz
# {"ok":true,"service":"helvyx"}
```

**Pourquoi Tailscale et pas WireGuard seul ?** WireGuard chiffre le transport,
mais l'adresse reste `http://10.0.0.x:8787` : pas de certificat, donc pas
d'installation PWA. WireGuard reste utile pour le PC et les transferts ;
Tailscale fournit l'URL HTTPS dont le téléphone a besoin.

**Alternative sans Tailscale** : un domaine (~10.–/an) + Caddy + ports 80/443.
Voir `docs/exploitation/REMOTE-ACCESS.md`. Le résultat doit être le même : une URL `https`.

### 1.2 Choisir un sujet ntfy

Aucun compte n'est nécessaire avec `ntfy.sh`. Il faut juste un **sujet secret**,
long et impossible à deviner :

```bash
openssl rand -hex 12
# exemple : 9f3c1a7b2e4d6f8a0b1c2d3e
```

Dans `~/.config/helvyx/config.toml` :

```toml
[notifications]
desktop = true
ntfy_url = "https://ntfy.sh"
ntfy_topic = "<sujet secret>"
quiet_start = "22:30"
quiet_end = "07:00"
lead_days = "7,3,1"       # rappels avant l'échéance (+ le jour même)
digest_enabled = true     # résumé groupé chaque matin
digest_time = "07:30"
ntfy_actions = true       # boutons « Terminer » / « +1 h » / « Demain 8h »
# ntfy_token = "tk_…"     # seulement si ton serveur ntfy exige un compte
```

Sur un serveur (Proxmox LXC, Pi) mets `desktop = false`. Pourquoi, et quel fuseau suivent les heures
calmes : [NTFY.md](../exploitation/NTFY.md#6-pièges-connus).

Le jeton ntfy peut aussi venir de l'environnement (`HELVYX_NTFY_TOKEN`, par
exemple dans un `EnvironmentFile=` `chmod 600` de l'unité systemd). Il est
envoyé en `Authorization: Bearer` et n'est jamais affiché ni logué.

Redémarre le service, puis teste :

```bash
helvyx notify test          # passe par Helvyx : titre, lien, historique
curl -d "test helvyx" https://ntfy.sh/<sujet secret>   # ntfy seul
```

Si le téléphone n'est pas encore abonné, le message est simplement perdu : ce
n'est pas grave, on retestera à la partie 3.

### 1.3 Afficher l'URL et le QR code

```bash
helvyx connect
```

La commande dit exactement ce qui est prêt et ce qui manque, affiche le QR code
(seulement si l'URL est en `https`) et rappelle le sujet ntfy.

---

## Partie 2 — sur le téléphone Android

### 2.1 Installer Tailscale (obligatoire avec l'option 1.1)

1. Play Store → **Tailscale**.
2. Ouvre l'app → **Sign in** avec **le même compte** que sur l'ordinateur
   (Google, GitHub, Microsoft ou e-mail).
3. Active l'interrupteur **Connected**.
4. Ouvre l'URL `https://helvyx.….ts.net` dans Chrome : la page de connexion
   Helvyx doit apparaître.

Si l'URL ne répond pas : Tailscale est déconnecté, ou le téléphone n'est pas
sur le même tailnet.

### 2.2 Installer ntfy (notifications)

1. Play Store ou **F-Droid** → **ntfy**.
2. Bouton **+** → **Subscribe to topic** → colle **exactement** le sujet
   (`helvyx-…`), sans espace.
3. Android → Paramètres → Applications → ntfy → Notifications : **autoriser**.
4. Dans les réglages de notification ntfy, choisis **Alerte** (pas Silencieux)
   et autorise l'affichage sur l'écran verrouillé.
5. Batterie → **Sans restriction** (sinon les notifications peuvent arriver en
   retard, voire jamais).
6. Test : `curl -d "test" https://ntfy.sh/<sujet>` depuis l'ordinateur, puis
   verrouille le téléphone pour vérifier l'écran verrouillé.

#### Ce que le téléphone reçoit

| Quand | Titre | Priorité ntfy |
|---|---|---|
| 7 et 3 jours avant (`lead_days`) | « Dans 3 jours : … » | 3 (normale) |
| la veille | « Demain : … » | 4 (haute) |
| le jour même | « Aujourd'hui : … » | 4 (haute) |
| échéance dépassée (une seule fois) | « En retard : … » | 5 (urgente) |
| chaque matin à `digest_time` | « Ta journée : 2 échéances, 1 en retard… » | 3, ou 4 s'il y a du retard |

- Toucher la notification ouvre Helvyx sur la tâche (`…/?task=12`) ou sur
  Aujourd'hui pour le résumé.
- Boutons d'une tâche : **Terminer**, **+1 h**, **Demain 8h** (heure de
  `calendar.timezone`) ; toucher la notification ouvre la tâche. Les autres
  notifications ont un bouton **Ouvrir**. Quand l'heure reportée arrive, une
  notification « Rappel : … » (priorité 4) part, sans changer l'échéance (sauf pendant les heures calmes,
  où elle attend la fin de la fenêtre). Chaque bouton ne marche qu'une fois, pendant
  7 jours ; utiliser l'un désactive les autres. Le téléphone doit être sur
  Tailscale pour qu'ils fonctionnent (le jeton transite par ntfy.sh : garde un
  sujet long et secret, ou `ntfy_actions = false`).
- Sécurité des boutons : voir [NTFY.md](../exploitation/NTFY.md#6-pièges-connus).
- Heures calmes : **rien** ne sonne pendant la fenêtre, même en retard ; tout
  part à la fin de la fenêtre. Laisser `quiet_start` et `quiet_end` vides pour
  désactiver.
- Jamais deux fois le même rappel, même après un redémarrage. Un échec réseau
  est retenté 3 fois, puis visible avec `helvyx notify history`.
- Le résumé n'est envoyé que s'il y a quelque chose (échéance, retard ou
  événement aujourd'hui), au plus tard 4 h après `digest_time`.

Réglages modifiables depuis Helvyx (ou l'API `PUT /api/notifications/settings`) :
heures calmes, jours de rappel, résumé et son heure, ntfy actif, boutons.
L'URL, le sujet et le jeton ntfy restent dans `config.toml`.

#### Sur le PC (abonné ntfy)

Le PC reçoit les mêmes messages via un script abonné au sujet
(`curl -s https://ntfy.sh/<sujet>/json`). Chaque ligne JSON contient
`title`, `message`, `priority` (1–5), `tags` et `click` (lien Helvyx) ; les
boutons sont dans `actions` (à ignorer si le script ne les gère pas).

Quand une tâche ouverte dépasse son échéance, le serveur envoie une seule
notification ntfy urgente. Elle arrive même si Helvyx est fermé ou que
l'écran du téléphone est verrouillé. En touchant la notification, Helvyx s'ouvre
sur l'adresse Tailscale : Tailscale doit donc être connecté pour accéder aux
détails et choisir « Terminer », « Garder en retard » ou « Me rappeler ».

Le serveur doit être allumé et connecté à Internet pour envoyer ce rappel.
S'il était arrêté, il rattrape les échéances récentes à son redémarrage.

### 2.3 Installer Helvyx comme application (PWA)

1. Ouvre l'URL `https://…` dans **Chrome** (pas dans un navigateur intégré).
2. Connecte-toi avec le compte Helvyx.
3. Menu **⋮** → **Installer l'application** (ou « Ajouter à l'écran d'accueil »).
4. L'icône Helvyx apparaît sur l'écran d'accueil ; elle s'ouvre en plein écran,
   comme une application.

Helvyx est une **PWA installable** avec manifeste, icônes, service worker et
navigation mobile. L'écran et les barres de navigation restent fixes; seules
les listes et les pages longues défilent à l'intérieur, comme dans une app.
Si le serveur est indisponible, Helvyx affiche un écran « hors ligne » avec les
étapes de reconnexion et un bouton Réessayer. Les données (`/api/…`) ne sont
pas gardées en cache : l'app ne présente pas des notes ou dates périmées.

### 2.4 Ajouter le calendrier

L'app Google Calendar pour Android **n'accepte pas** les abonnements par URL.
Deux solutions :

- **Google Calendar** : ouvre `calendar.google.com` dans Chrome (version
  ordinateur), « Autres agendas » → **+** → **À partir de l'URL**, colle
  l'adresse donnée par `helvyx connect` (`https://…/cal/<token>/helvyx.ics`).
  L'agenda apparaît ensuite sur le téléphone après synchronisation.
- **Etar** (F-Droid) ou une app qui gère les abonnements ICS : ajoute l'URL
  directement.

Le token du calendrier est un secret de lecture : ne le partage pas.

### 2.5 Vérifier

- Envoie une notification depuis Helvyx → **Réglages → Envoyer un test**.
- Verrouille le téléphone et envoie un test ntfy : la notification doit
  apparaître sur l'écran verrouillé.
- Rouvre la PWA et vérifie que les tâches, l'agenda et le bouton de
  synchronisation restent utilisables dans la navigation mobile.
- `helvyx doctor` sur l'ordinateur doit montrer :

```
✓ Téléphone Android   prêt : ouvrir https://… dans Chrome puis « Installer l'application »
```

---

## Application, PWA ou Termux ?

| Besoin | Solution | Statut |
|---|---|---|
| Utiliser Helvyx tous les jours | **PWA installée** (icône, plein écran, hors ligne) | prêt |
| Recevoir les rappels, écran verrouillé inclus | **app ntfy** | prêt ; active « Afficher sur l’écran verrouillé » |
| Joindre le serveur hors de la maison | **app Tailscale** | prêt |
| Terminal, diagnostic, SSH | **Termux** (optionnel) | prêt, non requis |
| APK autonome (wrapper TWA) | Bubblewrap | voir « APK (optionnel) » |

La PWA installée reste l'application de référence : elle s'installe et s'épingle
sans store. Un APK (wrapper TWA, section « APK (optionnel) ») peut s'y ajouter sans
changer le backend.

## APK (optionnel) : wrapper TWA avec Bubblewrap

Le wrapper ouvre la même adresse HTTPS en plein écran, dans Chrome. Les mises à jour
de l'interface passent par le serveur : **pas de nouvel APK** pour un changement de
page. Il faut reconstruire l'APK seulement si change l'icône, le nom, l'identifiant
d'application (`packageId`), la clé de signature, les couleurs ou les raccourcis.

Réglages actuels du wrapper :

- barre d'état et barre de navigation en `#000000` ;
- deux raccourcis (appui long sur l'icône) : « Nouvelle tâche » → `/?action=new-task`
  et « Agenda » → `/?view=calendar`.

Le manifeste web repris dans l'APK est celui du serveur en ligne : tant que le
serveur n'est pas redéployé, il reflète l'ancienne version. Redéployer avant de
construire.

### 1. Côté serveur : Digital Asset Links

Dans `config.toml` (les valeurs réelles restent dans la config du serveur, jamais dans le dépôt) :

```toml
[android]
package_name = "<identifiant-application>"          # ex. ch.exemple.app
sha256_cert_fingerprints = ["<AA:BB:…, 32 paires hex>"]
```

Sans ces deux champs, `/.well-known/assetlinks.json` répond `[]`. Une empreinte mal
formée est ignorée (un avertissement est écrit dans le journal, sans la valeur).

### 2. Côté PC de build

- JDK 17 : Bubblewrap ne télécharge pas un JDK binaire (il récupère les sources
  OpenJDK). Installer un JDK 17 binaire (Temurin) dans un dossier utilisateur, puis
  le déclarer : `bubblewrap updateConfig --jdkPath <dossier-jdk17>`.
- Android SDK : `cmdline-tools` officiels, puis `platform-tools`, `platforms;android-34`,
  `build-tools;34.0.0`. Les licences se acceptent une fois avec `sdkmanager --licenses`
  (à faire par la personne qui possède le PC).
- CLI : `npm i -g --prefix ~/.local @bubblewrap/cli`.
- Dossier de travail **hors du dépôt**, par exemple `~/work/<nom>-apk/`.

### 3. Clé de signature : ne jamais la commiter

- Générer le keystore hors du dépôt, mode 600, mot de passe aléatoire dans un fichier
  mode 600 (`~/.config/<nom>-apk/`). Ne jamais écrire le mot de passe dans une commande,
  un historique shell, une note ou un message.
- Ajouter `*.keystore`, `*.jks` et `twa-manifest.json` au `.gitignore` du dossier de
  travail, jamais au dépôt.
- Sauvegarder le keystore et son mot de passe hors du PC. Sans eux, l'APK installé ne
  peut plus être mis à jour.
- Seule l'empreinte SHA-256 est publique. La récupérer :
  `keytool -list -v -keystore <keystore> -storepass:file <fichier-mot-de-passe> | grep SHA256`.

### 4. Construire et installer

1. Écrire `twa-manifest.json` (identifiant, URL `https://<hôte>/`, couleurs, icônes).
   Pour une mise à jour, mettre un `appVersionCode` supérieur à celui de tout APK déjà
   installé et signer avec le même keystore (même SHA-256) : l'APK s'installe alors
   par-dessus, sans désinstaller.
2. `bubblewrap build` → `app-release-signed.apk`.
3. Copier l'APK sur le téléphone (via Tailscale) et l'installer en autorisant la
   source pour cette seule installation.
4. Vérifier : pas de barre d'adresse (sinon l'assetlinks n'est pas vérifié ; l'app
   marche quand même) et les rappels ntfy arrivent toujours.

Limite connue : Chrome doit vérifier le domaine tailnet via `assetlinks.json`. Si la
vérification échoue, l'APK affiche une barre d'adresse : garder la PWA installée comme
solution de repli.

### Termux (optionnel)

Termux ne remplace pas la PWA : c'est un terminal Android pour vérifier ou
scripter. Installe-le depuis **F-Droid** (la version Play Store est obsolète).

```bash
pkg update && pkg install curl
curl -fsS https://helvyx.….ts.net/healthz

# Recevoir les notifications ntfy en direct dans le terminal :
curl -s https://ntfy.sh/<sujet secret>/json

# Ouvrir Helvyx depuis le terminal :
termux-open-url https://helvyx.….ts.net
```

Avec `openssh`, Termux peut aussi se connecter au Pi :

```bash
pkg install openssh
ssh admin@10.0.0.x        # via WireGuard, ou l'IP Tailscale
```

### Mettre à jour l'APK

Un nouvel APK ne sert que si change l'icône, le nom, les couleurs de l'écran de
départ ou l'adresse. Les pages viennent du serveur : une nouvelle version de
Helvyx s'affiche sans nouveau APK (voir le début de la section).

1. Dans `twa-manifest.json`, augmenter `appVersionCode` (entier, toujours plus
   haut que le précédent) et `appVersion`. Même `packageId`, même keystore : avec
   une autre clé, Android refuse la mise à jour (voir « Clé de signature »).
2. `bubblewrap build`, puis comparer l'empreinte de l'APK avec celle déclarée
   dans `assetlinks.json` (voir « Construire et installer »).
3. Copier `app-release-signed.apk` sur le téléphone (USB, Syncthing ou autre voie
   privée), l'ouvrir et choisir « Mettre à jour ». Pas besoin de désinstaller.

---

## iPhone (bonus)

Même principe : app **Tailscale**, app **ntfy**, puis Safari → Partager →
**Sur l'écran d'accueil**. Les notifications web iOS exigent iOS 16.4+ et une
PWA installée ; l'app ntfy fonctionne partout, c'est pour ça qu'on l'utilise.

---

## Dépannage

| Symptôme | Cause probable | Solution |
|---|---|---|
| Pas de bouton « Installer » | URL en `http://`, ou déjà installée | `helvyx doctor` ; passer en `https` |
| L'URL `ts.net` ne répond pas | Tailscale déconnecté sur le téléphone | ouvrir Tailscale → Connected |
| Notifications muettes | mauvais sujet, batterie optimisée | recopier le sujet ; « Sans restriction » |
| `helvyx notify test` : « 401/403 … jeton » | serveur ntfy protégé | `ntfy_token` ou `HELVYX_NTFY_TOKEN` |
| Rien la nuit, tout à 07:00 | heures calmes | normal ; ajuster `quiet_start`/`quiet_end` |
| Bouton « Terminer » sans effet | Tailscale coupé ou bouton déjà utilisé | rouvrir Helvyx |
| Session perdue sans cesse | cookie `Secure` sans HTTPS | `secure_cookies = false` en http, ou passer en https |
| Calendrier absent | Google Calendar mobile n'ajoute pas d'URL | passer par `calendar.google.com` |
| QR code illisible | terminal trop petit | agrandir la fenêtre ou copier l'URL |
| `tailscale serve` échoue | HTTPS pas activé sur le tailnet | `sudo tailscale serve --bg 8787` puis suivre le lien d'activation |

## Ce qu'il ne faut jamais faire

- Exposer le port 8787/8788 directement sur Internet.
- Utiliser un sujet ntfy court ou devinable.
- Partager le token du calendrier.
- Mettre un mot de passe dans un message, un fichier versionné ou un log.
