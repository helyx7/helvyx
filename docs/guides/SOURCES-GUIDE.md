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

### Les sept types de sources

| Type | Réglages | Ce que ça rapporte |
|---|---|---|
| `ics` | `url` | Agenda (iCalendar). `webcal://` devient `https://`. |
| `rss` | `url` | Flux RSS, Atom ou JSON Feed (200 entrées max, 4 MiB). |
| `caldav` | `url`, `username`, `password` | Un calendrier CalDAV. L'adresse enregistrée est celle **du calendrier lui-même** (collection). Helvyx peut la trouver à partir de l'adresse du serveur (section 10). |
| `webdav` | `url`, `username`, `password` | Les 40 premiers fichiers `.md`, `.txt`, `.pdf` d'un dossier, 4 MiB chacun. |
| `github` | `password` (jeton) | Les tickets et pull requests GitHub qui te sont assignés. |
| `gitlab` | `url`, `password` (jeton) | Les tickets et merge requests GitLab qui te sont assignés. |
| `local` | `path` | Un dossier du serveur, situé sous `[sources] local_roots`. |

Toutes les sources sont en **lecture seule**. Pour les adresses distantes :

- `https://` obligatoire ;
- adresses locales ou privées refusées, sauf avec
  `[sources] allow_private_ics = true` dans `config.toml` ;
- avec CalDAV et WebDAV, identifiants dans leurs champs (jamais dans
  l'adresse) et redirections refusées.

Les mots de passe et les jetons restent sur le serveur, dans un fichier privé
par source, et ne sont jamais renvoyés au navigateur.

Si le même événement se trouve dans deux sources, la première le garde. Quand
elle est retirée ou désactivée, il continue avec l'autre à la synchronisation suivante. Un
événement que tu as créé à la main n'est jamais remplacé.

Helvyx ne lit pas encore les boîtes mail.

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
10. [CalDAV — Radicale, Fastmail et autres serveurs](#10-caldav--radicale-fastmail-et-autres-serveurs)
11. [Flux RSS / Atom et dossiers locaux](#11-flux-rss--atom-et-dossiers-locaux)
12. [Dépannage rapide](#12-dépannage-rapide)
13. [Tester une source avant de l'enregistrer](#13-tester-une-source-avant-de-lenregistrer)
14. [GitHub et GitLab — tickets assignés](#14-github-et-gitlab--tickets-assignés)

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

Où trouver le lien, étape par étape :

1. Ouvre [outlook.office.com](https://outlook.office.com) → **Calendrier**
   (icône dans la barre de gauche).
2. Menu **Calendriers partagés** (ou **Partager**) → choisis ton calendrier
   principal → **Publier un calendrier**.
3. Sous « Détails de publication », choisis **Tous les détails** : sinon le
   lien ICS n'expose que les titres des rendez-vous.
4. Copie le **lien ICS** affiché après publication.
5. Ajoute une source `ics` dans Helvyx et colle ce lien.

⚠️ Le lien ICS est un secret : quiconque le possède voit ton agenda. S'il
fuite, republie le calendrier pour obtenir un nouveau lien.

### Méthode B — DavMail

Utile quand ton organisation bloque la publication ICS. DavMail s'installe et
se configure à part ; Helvyx ne fait que consommer son CalDAV. Voir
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
2. Ouvre le menu **Gérer / Exporter le calendrier** (le libellé exact varie
   selon la version de Moodle).
3. Choisis le format **iCal (.ics)** : Moodle génère une URL d'export.
4. Copie cette URL — elle contient un **jeton personnel** : c'est l'adresse à
   donner à Helvyx.
5. Ajoute une source `ics` dans Helvyx et colle cette URL.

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

Si DavMail tourne sur la même machine que Helvyx :

1. Mets `[sources] allow_private_ics = true` dans `config.toml`, puis redémarre
   Helvyx.
2. Ajoute une source `caldav` avec l'adresse
   `http://127.0.0.1:1080/users/<ton adresse>/calendar/`, ton identifiant et le
   mot de passe DavMail.

`http://` n'est accepté que pour CalDAV et une adresse IP de bouclage
(`127.x.x.x` ou `[::1]`). `localhost` ou une autre machine demandent `https://`.

---

## 9. Nextcloud / WebDAV — notes et documents

### Trouver un mot de passe d'application

1. Nextcloud → avatar (haut à droite) → **Paramètres personnels**.
2. Section **Sécurité** → **Appareils et sessions** (ou « Sécurité » selon la
   version) → tape un nom (par exemple `helvyx`) → **Générer un mot de
   passe**.
3. Copie-le tout de suite : il ne s'affiche qu'une seule fois. C'est ce mot
   de passe à mettre dans le champ `password` des sources `webdav` et
   `caldav` — pas celui de ton compte.

### Lire un dossier en WebDAV

1. App **Fichiers** → ouvre le dossier à lire → note son chemin.
2. L'adresse WebDAV a la forme
   `https://<ton-serveur>/remote.php/dav/files/<user>/<dossier>`.
3. Ajoute une source `webdav` (🟢) : cette adresse, ton utilisateur, le mot
   de passe d'application. Limite : 40 fichiers, 4 MiB chacun.

### Lire un calendrier (CalDAV)

1. App **Agenda** → menu du calendrier → **Copier le lien privé**.
2. Ajoute une source `caldav` (🟢) avec l'adresse du calendrier, ton
   utilisateur et le même mot de passe d'application.

---

## 10. CalDAV — Radicale, Fastmail et autres serveurs

Helvyx parle CalDAV directement : une source `caldav` avec `url`, `username`
et `password`. L'adresse enregistrée est celle **du calendrier lui-même** (sa
collection).

### Trouver l'adresse à partir du serveur

Avec l'adresse du serveur, l'utilisateur et le mot de passe, Helvyx liste les
calendriers du compte ; tu choisis, et l'adresse exacte est enregistrée.

| Service | Adresse de départ |
|---|---|
| Nextcloud | `https://<ton-serveur>/remote.php/dav/` |
| Radicale | `https://<ton-serveur>/` |
| Fastmail | `https://caldav.fastmail.com/` |

Helvyx ne contacte que ce serveur. S'il renvoie vers un autre (c'est le cas
d'iCloud), la recherche s'arrête et le mot de passe n'est pas envoyé : entre
alors l'adresse du calendrier à la main, comme ci-dessous.

Pour les développeurs : `POST /api/sources/discover` (session requise) avec
`{ "url": "...", "username": "...", "password": "..." }` répond
`[{ "name", "url" }]` et n'enregistre rien.

### Radicale

1. Ouvre ton Radicale dans un navigateur : `https://<ton-serveur>/`.
   L'interface liste tes calendriers.
2. Clique sur le calendrier voulu et copie l'adresse depuis le champ d'URL
   (lecture seule) affiché sur la page : c'est l'URL de la collection
   (souvent terminée par `/calendar/`). Ne copie pas celle de la barre du
   navigateur.
3. Identifiants : ton utilisateur et ton mot de passe **Radicale** (pas ceux
   de ton mail).
4. Ajoute une source `caldav` avec cette adresse, cet utilisateur et ce mot
   de passe.

### Fastmail

1. Crée un mot de passe d'application : **Paramètres** → **Confidentialité**
   → **Mots de passe d'application** → **Générer**. C'est lui à mettre dans
   le champ `password`.
2. L'utilisateur est ton adresse Fastmail complète.
3. L'adresse du calendrier a la forme
   `https://caldav.fastmail.com/dav/calendars/user/<user>/<calendrier>/` :
   le dernier segment est le nom du calendrier.
4. Ajoute une source `caldav` avec cette adresse.

### Autre serveur

1. Cherche dans la documentation du serveur l'« URL du calendrier » (elle
   s'appelle aussi collection, principal URL ou calendar address).
2. S'il existe une interface web (Radicale, Nextcloud…), liste les calendriers
   et copie l'adresse affichée.
3. Ajoute la source `caldav`, puis teste-la (section 13) : un 404 signifie
   que l'adresse n'est pas celle du calendrier.

---

## 11. Flux RSS / Atom et dossiers locaux

### Flux RSS / Atom

1. Repère l'adresse du flux : icône RSS en bas de page, ou champ « Flux » des
   réglages du site.
2. Ouvre l'adresse dans un navigateur : tu dois voir une liste d'entrées
   (titre, date, lien). Un JSON Feed (1.0 ou 1.1) convient aussi.
3. Ajoute une source `rss` (🟢) et colle l'adresse. Limite : 200 entrées,
   4 MiB.

### Dossier local

1. Mets le dossier sur la machine qui héberge Helvyx (copie, Syncthing…).
2. Autorise son dossier parent dans `config.toml` :
   `[sources] local_roots = ["/chemin/vers/coffres"]`, puis redémarre Helvyx.
3. Ajoute une source `local` et choisis le dossier.

Pour un **coffre Obsidian** : laisse Syncthing synchroniser le coffre dans un
dossier autorisé, puis pointe la source `local` dessus. Helvyx lit le
Markdown (callouts, liens internes, blocs de code) ; les nouvelles notes
arrivent à la synchro suivante.

---

## 12. Dépannage rapide

| Symptôme | Cause probable | Que faire |
|---|---|---|
| 401 / 403 (identifiants refusés) | Mot de passe de compte au lieu d'un mot de passe d'application, ou identifiants dans l'URL. | Génère un mot de passe d'application (sections 5, 9, 10) et mets-le dans le champ `password` — jamais dans l'adresse. |
| 404 (adresse introuvable) | URL du compte ou du dossier au lieu de celle du calendrier. | Recopie l'adresse depuis l'interface web du service ; pour CalDAV, vérifie qu'elle pointe sur la collection du calendrier. |
| Timeout / connexion qui pend | Serveur injoignable, pare-feu, ou route réseau. | Teste l'URL dans un navigateur ; vérifie Tailscale ou la route ; pour WebDAV, 40 fichiers / 4 MiB max par dossier. |
| Erreur TLS (certificat) | `https://` avec un certificat auto-signé ou expiré. | Corrige le certificat côté serveur, ou passe par Tailscale (`tailscale serve`) qui fournit le HTTPS. |
| Source privée refusée | IP privée dans l'adresse sans autorisation. | Pour une adresse CalDAV privée : `[sources] allow_private_ics = true` dans `config.toml` (le flag couvre les adresses CalDAV privées, pas `http://` pour les ICS), puis redémarre Helvyx. Le `http://` CalDAV n'est accepté que sur la boucle `127.x.x.x` / `[::1]`, et seulement avec ce même réglage (sans lui, erreur 400 ; section 8). |
| Le test passe mais rien n'apparaît | La source vient d'être ajoutée ; sa première synchronisation a eu lieu à l'ajout, mais peut avoir échoué silencieusement. | Déclenche une synchronisation manuelle et lis le message d'état ou d'erreur affiché sur la source. Sinon, patiente le prochain cycle automatique : il a lieu toutes les 15 minutes. |

---

## 13. Tester une source avant de l'enregistrer

Dans l'assistant, appuie sur **Tester la connexion** avant **Ajouter et
synchroniser**. Le test lit la source une fois (30 s maximum), n'enregistre
rien et affiche le nombre d'éléments ou l'erreur.

Pour les développeurs : `POST /api/sources/test` (session requise) avec
`{ "kind": "...", "config": { ... } }` répond
`{ ok, count, sample_titles, latency_ms, message, detail }`.

Après un rechargement manuel des sources, attends **30 secondes** avant le
suivant.

---

## 14. GitHub et GitLab — tickets assignés

Helvyx lit seulement ce qui t'est **assigné**, et n'écrit jamais rien.

- Un ticket avec une échéance (la sienne sur GitLab, sinon celle de son jalon)
  devient une tâche, terminée quand le ticket est fermé ou fusionné.
- Un ticket sans échéance arrive dans la Boîte, et la quitte quand il est fermé.
- Une tâche datée a les rappels habituels, sur ntfy aussi s'il est activé.
- Un ticket qui ne t'est plus assigné, ou dont tu perds l'accès, sort de la
  liste : Helvyx ne voit plus sa fermeture, et sa tâche reste ouverte jusqu'à ce
  que tu la termines.
- Un ticket déjà fermé avant l'ajout de la source n'est pas importé.
- Helvyx lit jusqu'à 1000 entrées ouvertes de chaque liste, et les 100 dernières
  fermées, avec 30 Mo au plus par liste. Si une liste n'est pas lue jusqu'au bout,
  la source le dit et garde ce qui est déjà lu.

### GitHub

1. Sur GitHub : **Settings** → **Developer settings** → **Personal access
   tokens** → **Fine-grained tokens**. Choisis les dépôts, puis les droits
   **Issues** et **Pull requests** en **Read-only**.
2. Ajoute une source `github` et colle le jeton dans `password`. Il n'y a pas
   d'adresse à donner. GitHub Enterprise n'est pas pris en charge.

### GitLab

1. Sur GitLab : **Preferences** → **Access tokens**. Coche seulement
   `read_api`.
2. Ajoute une source `gitlab` : l'adresse de ton GitLab
   (`https://gitlab.com/` si elle est vide) et le jeton dans `password`.

Un jeton expire : Helvyx affiche alors qu'il est refusé. Crées-en un nouveau et
remplace-le sur la même source ; les tâches restent. Une seule source par
serveur : un second compte GitHub n'est pas possible.
