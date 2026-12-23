# DavMail : passerelle Microsoft 365 pour Helvyx

DavMail est une passerelle locale. Il se connecte à ton compte Microsoft 365
et l'expose en **IMAP** (mails, port 1143) et **CalDAV** (agenda, port 1080),
uniquement sur `127.0.0.1` du conteneur Helvyx.

Helvyx sait déjà lire un agenda CalDAV (source `caldav`), mais ne lit pas
encore l'IMAP (mails). Ce kit sert d'abord à savoir si ton compte Microsoft 365
laisse passer.

Les fichiers prêts à l'emploi :
- `deploy/davmail.properties.example` : la configuration
- `deploy/davmail.service` : le service systemd
- `scripts/davmail-check.sh` : le test final

## Les 5 étapes

Tout se fait dans le conteneur Helvyx, en tant que `root`.

1. **Installer DavMail 7.1.0** (Java 8 ou plus récent requis) :
   ```bash
   apt install default-jre-headless unzip
   install -d /opt/davmail && cd /opt/davmail
   curl -fsSLO https://downloads.sourceforge.net/project/davmail/davmail/7.1.0/davmail-7.1.0-4498.zip
   unzip -oq davmail-7.1.0-4498.zip && rm davmail-7.1.0-4498.zip
   chmod +x /opt/davmail/davmail
   # Pas de lien symbolique : le lanceur cherche ses .jar à côté de lui-même.
   printf '#!/bin/sh\nexec /opt/davmail/davmail "$@"\n' > /usr/local/bin/davmail
   chmod 755 /usr/local/bin/davmail
   command -v davmail                              # doit afficher /usr/local/bin/davmail
   ```
   Alternative : paquet Debian `davmail`, si sa version est 7.1+ ; alors
   remplace `/usr/local/bin/davmail` par `command -v davmail` (service, étape 3).

2. **Copier la configuration** et la fermer aux autres :
   ```bash
   install -d -o helvyx -g helvyx -m 700 /srv/helvyx/davmail
   cp deploy/davmail.properties.example /srv/helvyx/davmail/davmail.properties
   chmod 600 /srv/helvyx/davmail/davmail.properties
   chown helvyx:helvyx /srv/helvyx/davmail/davmail.properties
   ```

3. **Obtenir le jeton Microsoft** (une seule fois). Lance DavMail à la main :
   ```bash
   sudo -u helvyx env HOME=/srv/helvyx/davmail \
     JAVA_TOOL_OPTIONS=-Djava.util.prefs.userRoot=/srv/helvyx/davmail/.java \
     /usr/local/bin/davmail /srv/helvyx/davmail/davmail.properties
   ```
   Le journal `/srv/helvyx/davmail/davmail.log` affiche une URL et un code
   (mode `O365DeviceCode`). Valide-les dans le navigateur de ton PC ou de ton
   téléphone, avec ton compte Microsoft 365 (MFA inclus). Le jeton est écrit dans
   `/srv/helvyx/davmail/.env.oauth`. Ensuite, arrête DavMail (Ctrl+C) :
   ```bash
   chown helvyx:helvyx /srv/helvyx/davmail/.env.oauth
   chmod 600 /srv/helvyx/davmail/.env.oauth
   ```
   Le mot de passe local demandé par DavMail n'est pas celui de ton compte Microsoft 365 :
   choisis un mot de passe long, dédié à DavMail.

4. **Lancer le service** :
   ```bash
   cp deploy/davmail.service /etc/systemd/system/davmail.service
   systemctl daemon-reload
   systemctl enable --now davmail
   ```

5. **Lancer le test** avec l'adresse de ton compte Microsoft 365 :
   ```bash
   ./scripts/davmail-check.sh <adresse du compte>
   ```
   Le script demande le mot de passe local (jamais en argument). Il vérifie
   le port IMAP, la connexion IMAP puis CalDAV.

## Si ça échoue

- **Le script dit « Refusé par Microsoft » (ligne `AADSTS…`)** : l'organisation qui
  gère ton compte Microsoft 365 bloque cet accès. Arrête-toi et demande-lui l'autorisation.
  Ne contourne pas le blocage.
- **Port 1143 absent** : `systemctl status davmail`, puis
  `tail -n 50 /srv/helvyx/davmail/davmail.log`.
- **Mot de passe refusé** : vérifie que tu saisis le mot de passe local de
  l'étape 3, pas celui de ton compte Microsoft 365.

Aucun secret n'est à coller dans le chat ni dans Git. Le dossier
`/srv/helvyx/davmail` (config, jeton, log) est déjà inclus dans la copie hors
site : `scripts/offsite.sh` le sauvegarde via `HELVYX_OFFSITE_EXTRA`.

## Et ensuite

Helvyx : ajoute la source `caldav` (déjà supportée) ; la source `imap` n'existe
pas encore, à ajouter seulement si le test passe. Recette :
[`docs/guides/ADDING-A-SOURCE.md`](ADDING-A-SOURCE.md). Lecture seule au départ, et
Helvyx garde le mot de passe DavMail dans un fichier privé, jamais dans la base (ADR-017).
