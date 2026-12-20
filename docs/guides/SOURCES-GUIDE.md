# Guide des sources Helvyx

Comment faire entrer ton agenda, tes mails, tes notes et tes documents dans
Helvyx. Chaque fournisseur est décrit avec **toutes les méthodes possibles**,
classées de la plus fiable à la moins fiable, et testables en un clic dans
l'assistant d'installation.

Public : les ami(e)s qui testent Helvyx. Tu n'as besoin de rien connaître à
l'avance — seulement d'un ordinateur, d'un téléphone, et des identifiants de
tes services habituels.

---

## Démarrage rapide en 5 minutes

### 1. Installer Helvyx (ordinateur)

```bash
./scripts/install.sh           # poste de bureau : binaire + service utilisateur
./scripts/install.sh system    # serveur (Proxmox LXC, Pi) : service système
```

Le script compile en release, installe le binaire, crée la config et la base.

### 2. Créer le compte

**Premier lancement, depuis le navigateur.** Tant qu'aucun compte n'existe,
ouvrir Helvyx (`http://127.0.0.1:8787`) mène à la page « Créer un compte »
(`/setup`) : un identifiant (sans espace, 64 caractères au plus) et un mot de
passe de 10 caractères au moins. Le compte sert seulement à t'identifier sur
ton installation ; aucune donnée ne quitte le serveur. Tu es connecté tout de
suite.

Dès qu'un compte existe, cette page est fermée pour de bon : `/setup` renvoie
vers l'accueil et `POST /api/setup` répond 409. Le premier qui ouvre la page
devient le propriétaire : crée le compte juste après l'installation, avant
d'ouvrir l'accès au réseau (Tailscale, LAN).

**Ou en ligne de commande** (fonctionne toujours, ferme aussi la page) :

```bash
./scripts/first-run.sh                 # compte + première synchro + état
# ou, à la main :
helvyx user add admin                  # mot de passe ≥ 8 caractères
```

### 3. Passer en HTTPS (Tailscale)

Obligatoire pour installer la PWA et pour les cookies sécurisés :

```bash
tailscale serve --bg 8787              # sur la machine qui héberge Helvyx
```

Puis dans `config.toml` :

```toml
base_url = "https://<machine>.<tailnet>.ts.net"
secure_cookies = true
```

Redémarre le service. Vérifie avec `helvyx doctor`.

### 4. Installer l'application sur le téléphone

1. Installe **Tailscale** sur le téléphone et connecte-le avec le **même
   compte** que sur l'ordinateur.
2. Ouvre `https://<machine>.<tailnet>.ts.net` dans **Chrome**.
3. Connecte-toi avec le compte Helvyx.
4. Menu **⋮** → **Installer l'application** (ou « Ajouter à l'écran d'accueil »).

L'APK Android natif arrive plus tard ; la PWA installable fait le travail
aujourd'hui, en plein écran, comme une vraie application.

### 5. Recevoir des notifications (ntfy)

Helvyx envoie ses rappels par **ntfy**. Installe l'app ntfy sur le téléphone et
suis [NTFY.md](../exploitation/NTFY.md) pour le serveur, le jeton et le sujet.

---

## Comment lire ce guide : les niveaux de fiabilité

Chaque méthode porte un badge, le même que dans l'assistant d'installation
(Réglages → « Ouvrir l'assistant d'installation »).

| Badge | Ce que ça veut dire |
|---|---|
| 🟢 **Fiable** | Lien ou protocole officiel, rien à maintenir. |
| 🟠 **À héberger toi-même** | Tu entretiens une passerelle ou une synchro. Si elle tombe, la source tombe avec. |
| 🔴 **Solution de repli** | Chemin indirect ou fragile, quand rien de mieux n'existe. |

Prends la méthode 🟢 quand elle existe.

### Les cinq types de sources

| Type | Réglages | Ce que ça rapporte |
|---|---|---|
| `ics` | `url` | Agenda (iCalendar). `webcal://` devient `https://`. |
| `rss` | `url` | Flux RSS ou Atom (200 entrées max, 4 MiB). |
| `caldav` | `url`, `username`, `password` | Un calendrier CalDAV. L'adresse doit être celle **du calendrier lui-même** (collection) : Helvyx ne fait pas de découverte. |
| `webdav` | `url`, `username`, `password` | Les 40 premiers fichiers `.md`, `.txt`, `.pdf` d'un dossier, 4 MiB chacun. |
| `local` | `path` | Un dossier du serveur, situé sous `[sources] local_roots`. |

Toutes les sources sont en **lecture seule**. Pour les adresses distantes :

- `https://` obligatoire ;
- adresses locales ou privées refusées, sauf avec
  `[sources] allow_private_ics = true` dans `config.toml` ;
- avec CalDAV et WebDAV, identifiants dans leurs champs (jamais dans
  l'adresse) et redirections refusées.

Les mots de passe restent sur le serveur et ne sont jamais renvoyés au
navigateur. Helvyx ne lit pas encore les boîtes mail.

---

## Sommaire

1. [Obsidian — notes et documents](#1-obsidian--notes-et-documents)
2. [Outlook / Microsoft 365 — agenda](#2-outlook--microsoft-365--agenda)
3. [Google Agenda — agenda](#3-google-agenda--agenda)
4. [Gmail — dates reçues par mail](#4-gmail--dates-reçues-par-mail)
5. [Apple iCloud — agenda](#5-apple-icloud--agenda)
6. [Proton — agenda](#6-proton--agenda)
7. [Moodle — cours et devoirs](#7-moodle--cours-et-devoirs)
8. [DavMail — passerelle Microsoft 365](#8-davmail--passerelle-microsoft-365)
9. [Nextcloud / WebDAV — notes et documents](#9-nextcloud--webdav--notes-et-documents)
10. [Flux RSS / Atom et dossiers locaux](#10-flux-rss--atom-et-dossiers-locaux)
11. [Tester une source avant de l'enregistrer](#11-tester-une-source-avant-de-lenregistrer)

---

## 1. Obsidian — notes et documents

| Méthode | Badge |
|---|---|
| Dossier local | 🟢 Fiable |
| Syncthing vers un dossier local | 🟠 À héberger toi-même |
| WebDAV | 🔴 Solution de repli |

### Méthode A — dossier local (avec ou sans Syncthing)

1. Mets ton coffre sur la machine qui héberge Helvyx, directement ou avec
   **Syncthing**.
2. Autorise son dossier parent dans `config.toml` :
   `[sources] local_roots = ["/chemin/vers/coffres"]`, puis redémarre Helvyx.
3. Ajoute une source `local` et choisis le dossier.

Helvyx affiche le Markdown (callouts, liens internes, blocs de code avec bouton
**Copier**). Les nouvelles notes arrivent à la synchro suivante.

### Méthode B — WebDAV

Si le coffre vit sur un cloud WebDAV, ajoute une source `webdav` avec l'adresse
du dossier et un mot de passe d'application. Limite : 40 fichiers, 4 MiB chacun.
Un gros coffre ne passera donc pas en entier : préfère la méthode A.

---

## 2. Outlook / Microsoft 365 — agenda

| Méthode | Badge |
|---|---|
| Lien ICS publié | 🟢 Fiable |
| DavMail (CalDAV) | 🟠 À héberger toi-même |

### Méthode A — lien ICS publié

1. Outlook sur le web → **Paramètres** → **Calendrier** → **Calendriers
   partagés** → **Publier un calendrier**.
2. Choisis « Tous les détails », publie, copie le **lien ICS**.
3. Ajoute une source `ics`.

### Méthode B — DavMail

Utile quand ton organisation bloque la publication ICS. Voir
[8. DavMail](#8-davmail--passerelle-microsoft-365).

---

## 3. Google Agenda — agenda

1. [calendar.google.com](https://calendar.google.com) → **Paramètres** → clique
   sur ton agenda → **Intégrer l'agenda**.
2. Copie l'**adresse secrète au format iCal**.
3. Ajoute une source `ics`.

⚠️ Cette adresse est un secret : quiconque la possède voit ton agenda. Si elle
fuite, réinitialise-la depuis la même page. Ne la mets jamais dans Git ni dans
une note partagée.

---

## 4. Gmail — dates reçues par mail

Helvyx ne lit pas encore les mails.

- 🟢 Gmail peut ajouter réservations et invitations à Google Agenda (réglage
  « Événements provenant de Gmail ») : branche alors le lien ICS de la
  [section 3](#3-google-agenda--agenda).
- 🔴 Pour une pièce jointe, enregistre-la dans un dossier que Helvyx lit.

---

## 5. Apple iCloud — agenda

| Méthode | Badge |
|---|---|
| Lien public (ICS) | 🟢 Fiable |
| CalDAV + mot de passe d'application | 🔴 Solution de repli |

### Méthode A — lien public

1. App Calendrier (iPhone, Mac ou icloud.com) → partage le calendrier →
   active **Calendrier public**.
2. Copie le lien `webcal://`. Toute personne qui l'a peut lire l'agenda.
3. Ajoute une source `ics`.

### Méthode B — CalDAV

1. Crée un mot de passe d'application sur
   [account.apple.com](https://account.apple.com).
2. Il faut l'adresse exacte de la collection CalDAV du calendrier, difficile à
   trouver : préfère la méthode A.
3. Ajoute une source `caldav`. N'utilise jamais ton mot de passe Apple
   principal.

---

## 6. Proton — agenda

1. Proton Calendar sur le web → **Paramètres** → **Calendriers** → ton
   calendrier → **Partager avec n'importe qui via un lien**.
2. Choisis « Tous les détails » et copie le lien (secret).
3. Ajoute une source `ics` (🟢).

Proton Bridge ne sert qu'aux mails (il ne fournit pas de calendrier), et
Helvyx ne les lit pas encore.

---

## 7. Moodle — cours et devoirs

Deux exports de Moodle. Le flux RSS donne les annonces, pas les échéances.

| Méthode | Badge | Ce que ça couvre |
|---|---|---|
| Export ICS du calendrier | 🟢 Fiable | Devoirs, sessions, échéances |
| Flux RSS du cours | 🔴 Solution de repli | Annonces et actualités du cours |

### Méthode A — export ICS

1. Connecte-toi à ton Moodle → **Calendrier** (ou l'onglet calendrier du
   cours).
2. **Gérer / Exporter le calendrier** → choisis le format **iCal (.ics)** et
   copie l'URL d'export (elle contient un jeton personnel).
3. Ajoute une source `ics` dans Helvyx.

### Méthode B — flux RSS

1. Sur la page du cours, cherche le bloc **RSS** / « Flux du cours » (selon
   le thème) et copie son URL.
2. Ajoute une source `rss` : Helvyx récupère les titres, textes et liens.

⚠️ L'URL d'export ICS contient un jeton : traite-la comme un secret (comme
l'URL ICS de Google).

---

## 8. DavMail — passerelle Microsoft 365

DavMail expose un compte Microsoft 365 en CalDAV (port 1080) et IMAP (port
1143) sur la machine locale. Installation complète : [DAVMAIL.md](DAVMAIL.md).

Pour l'ajouter comme source `caldav`, Helvyx exige une adresse `https://` :

1. Place le port CalDAV de DavMail derrière un accès HTTPS que le serveur
   Helvyx peut joindre (reverse proxy ou réseau privé).
2. Si cette adresse est locale ou privée, mets
   `[sources] allow_private_ics = true` dans `config.toml`.
3. Ajoute la source avec l'adresse du calendrier, ton identifiant et le mot de
   passe DavMail.

Une adresse `http://127.0.0.1:1080/…` est refusée par le formulaire.

---

## 9. Nextcloud / WebDAV — notes et documents

1. Nextcloud → **Paramètres** → **Sécurité** → crée un mot de passe
   d'application.
2. Fichiers : copie l'adresse WebDAV du dossier à lire et ajoute une source
   `webdav` (🟢).
3. Agenda : app Agenda → menu du calendrier → **Copier le lien privé**, puis
   ajoute une source `caldav` (🟢).

---

## 10. Flux RSS / Atom et dossiers locaux

- **RSS / Atom** (🟢) : copie l'adresse du flux et ajoute une source `rss`.
- **Dossier local** (🟢) : autorise-le dans `[sources] local_roots`, redémarre,
  puis ajoute une source `local`.

---

## 11. Tester une source avant de l'enregistrer

Dans l'assistant, appuie sur **Tester la connexion** avant **Ajouter et
synchroniser**. Le test lit la source une fois (30 s maximum), n'enregistre
rien et affiche le nombre d'éléments ou l'erreur.

Pour les développeurs : `POST /api/sources/test` (session requise) avec
`{ "kind": "...", "config": { ... } }` répond
`{ ok, count, sample_titles, latency_ms, message, detail }`.

Après un rechargement manuel des sources, attends **30 secondes** avant le
suivant.
