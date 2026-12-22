# Guide de playtest Helvyx

Teste Helvyx pour la première fois ? Ce guide te mène de zéro à un Helvyx
fonctionnel sur ta machine : installation, création de ton compte, première
source, accès depuis le téléphone, puis retour de tes impressions.

Public : les ami(e)s qui testent Helvyx. Tu n'as besoin de rien connaître à
l'avance — seulement d'un ordinateur Linux et, si tu le veux, d'un téléphone.

Compte une demi-heure pour l'installation et la création du compte. Le reste
dépend des sources que tu ajoutes.

---

## Sommaire

1. [Prérequis](#1-prérequis)
2. [Installer Helvyx](#2-installer-helvyx)
3. [Premier lancement et création du compte](#3-premier-lancement-et-création-du-compte)
4. [Ajouter une première source](#4-ajouter-une-première-source)
5. [Accès depuis le téléphone (optionnel)](#5-accès-depuis-le-téléphone-optionnel)
6. [Donner ton retour de playtest](#6-donner-ton-retour-de-playtest)

---

## 1. Prérequis

- **Linux** — Helvyx tourne sur une machine Linux (poste de bureau ou petit
  serveur).
- **git** — pour récupérer le code : `git --version`.
- **Rust et cargo** — le script d'installation compile Helvyx. Installe-les
  avec [rustup](https://rustup.rs) si besoin : `curl --proto '=https'
  --tlsv1.2 -sSf https://sh.rustup.rs | sh`, puis
  `source "$HOME/.cargo/env"`. Vérifie avec `cargo --version`.
- **Un téléphone (optionnel)** — seulement pour l'étape 5, l'accès mobile.

Pas besoin de Docker, de compte Helvyx en ligne, ni de service tiers pour
démarrer.

---

## 2. Installer Helvyx

Récupère le code et lance le script d'installation :

```bash
git clone https://github.com/helyx7/helvyx.git
cd helvyx
./scripts/install.sh           # poste de bureau : binaire + service utilisateur
./scripts/install.sh system    # serveur (Proxmox LXC, Pi) : service système
```

Le script compile en release, installe le binaire, crée la config et la base.
La première compilation prend quelques minutes ; les suivantes sont plus
rapides.

Si tu testes sur ton poste personnel, prends la version **sans** `system` :
Helvyx tournera sous ton utilisateur, sans droits root.

---

## 3. Premier lancement et création du compte

### La page de création de compte

Démarre Helvyx (le script d'installation lance déjà le service ; sinon
`helvyx serve`), puis ouvre **http://127.0.0.1:8787** dans ton navigateur.

Sans compte, Helvyx te redirige vers `/setup` : la page **« Créer un compte »**.

Choisis :

- un **identifiant** : sans espaces, 64 caractères maximum ;
- un **mot de passe** : 10 caractères minimum.

Une fois le compte créé :

- tu es **connecté automatiquement** — pas besoin de te reconnecter ;
- `/setup` **se ferme pour de bon** : il ne sert qu'au tout premier compte,
  les visites suivantes demandent simplement tes identifiants.

Crée ce compte juste après l'installation, avant d'ouvrir l'accès au réseau
(Tailscale, LAN) : le premier qui ouvre la page devient propriétaire.

### Ce que ce compte veut dire

C'est le point qui inquiète tout le monde, alors le disons clairement : **ce
compte ne t'identifie que sur ta propre installation**. Il n'y a pas de
serveur Helvyx central, pas d'inscription en ligne, pas de compte
d'éditeur. Ton utilisateur, ton mot de passe et toutes tes données restent
**sur ta machine**. Rien ne part chez personne.

### Si la page ne suffit pas : le CLI

Le compte se crée aussi depuis le terminal :

```bash
./scripts/first-run.sh                 # compte + première synchro + état
# ou, à la main :
helvyx user add ton-nom                # mot de passe demandé, deux fois
```

`first-run.sh` demande le mot de passe deux fois, sans l'afficher, et enchaîne
avec une première synchronisation et un `helvyx doctor`.

---

## 4. Ajouter une première source

Une **source** est un endroit extérieur que Helvyx lit régulièrement, sans
jamais y écrire : un dossier de notes, un agenda ICS, un calendrier Moodle.

Deux chemins simples pour commencer :

- **Un dossier local** — tes notes, tes documents. Dans Helvyx : Réglages →
  **« Synchronisation et sources »** → ajoute le dossier.
- **Un lien ICS** — l'agenda ICS de Moodle, Outlook ou de ton service
  habituel : même écran, Réglages → « Synchronisation et sources », colle le
  lien et teste la source avant de l'enregistrer.

Tous les fournisseurs pris en charge (Obsidian, Outlook / Microsoft 365,
Google Agenda, Moodle, iCloud, Proton, CalDAV, WebDAV, flux RSS…) sont décrits
pas à pas dans [SOURCES-GUIDE.md](SOURCES-GUIDE.md), du plus fiable au moins
fiable.

Quand c'est en place, vérifie que tout est sain :

```bash
helvyx doctor
```

Il liste l'état de la base, des sources et du service. Corrige ce qu'il
signale avant d'aller plus loin.

---

## 5. Accès depuis le téléphone (optionnel)

Pour utiliser Helvyx sur le téléphone, il faut d'abord lui donner une adresse
**HTTPS**, sans quoi la PWA ne s'installe pas. Le chemin le plus simple est
**Tailscale** :

1. Installe **Tailscale** sur le téléphone et connecte-le avec le **même
   compte** que sur l'ordinateur.
2. Sur la machine qui héberge Helvyx : `tailscale serve --bg 8787`.
3. Ouvre `https://<machine>.<tailnet>.ts.net` dans **Chrome** sur le
   téléphone, connecte-toi avec ton compte Helvyx.
4. Menu **⋮** → **Installer l'application** : Helvyx s'ajoute à l'écran
   d'accueil comme une vraie application.

Le détail complet (config, base_url, cookies sécurisés) est dans
[REMOTE-ACCESS.md](../exploitation/REMOTE-ACCESS.md).

Un **APK Android** natif existe aussi : suis [ANDROID.md](ANDROID.md).

---

## 6. Donner ton retour de playtest

### Quoi tester

Passe chaque écran avec des données réelles, et essaie les deux tailles :

- [ ] **Aujourd'hui** — la vue du jour : tâches en retard, « À décider »,
  événements du jour.
- [ ] **Tâches** — créer, terminer, « Me rappeler » ou « Changer l'échéance ».
- [ ] **Agenda** — la semaine, les événements, une occurrence répétée.
- [ ] **Saisie rapide** — écris une phrase en français et vois ce qu'Helvyx
  en comprend.
- [ ] **Notes** — créer, épingler, taguer, chercher.
- [ ] **Sur téléphone et sur ordinateur** — l'interface doit rester nette et
  utilisable dans les deux cas.
- [ ] **Thème** — change le thème dans Réglages → Apparence (Noir et rouge,
  Blanc et rouge ou Automatique).
- [ ] **Menu** — sur ordinateur, une ligne sous l'en-tête ; sur téléphone,
  une barre plate en bas.
- [ ] **Bouton arrière de la souris** — il change de page.
- [ ] **Fermer une fenêtre** — appuie sur le bouton arrière pour la fermer.

En prime : une notification reçue, une source qui se resynchronise sans
erreur, et la Corbeille si tu as supprimé quelque chose.

### Comment signaler un bug

Ouvre une issue (ou écris ton retour) avec :

1. **ce que tu faisais** — l'écran et l'action, en une phrase ;
2. **ce que tu attendais**, puis **ce qui est arrivé** ;
3. **la sortie de `helvyx doctor`**, si le problème ressemble à un souci
   d'installation ou de synchro ;
4. **ton système** — distribution, taille d'écran (téléphone ou ordinateur).

### Ce qu'il ne faut jamais partager

Dans un bug, un log ou une capture d'écran :

- **jamais de mot de passe** — ni le tien, ni celui d'une source ;
- **jamais de jeton** (token ntfy, jeton de session, jeton ICS) ;
- **jamais d'info personnelle** — nom réel, adresse e-mail, adresse IP,
  adresse ICS privée. Coupe-colle et masque avant d'envoyer ; un lien ICS
  personnel est aussi sensible qu'un mot de passe.

En cas de doute, masque : on préfère toujours un retour un peu trop flou qu'un
secret qui fuite.

---

Bon playtest — et signale tout ce qui cloche, même les petites choses.
