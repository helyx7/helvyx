# Sécurité

## Signaler une faille

Ne publie pas la faille dans une issue ou une pull request publique.

Utilise le signalement privé de GitHub :
**Security → Report a vulnerability** sur le dépôt `helyx7/helvyx`
(« security advisories »). Le signalement reste visible seulement pour le mainteneur
et toi.

Indique, si tu peux :

- la version concernée (Réglages → À propos, ou `helvyx --version`) ;
- les étapes pour reproduire ;
- l'impact que tu imagines (lecture de données, contournement de connexion, etc.).

C'est un projet personnel : je réponds dès que possible, sans délai garanti. Je te tiens
au courant et je cite ton nom dans la note de version si tu le souhaites.

## Périmètre

Concerné : le binaire `helvyx`, l'interface web, les scripts d'installation et de mise à
jour (`scripts/`), la configuration des notifications et des jetons.

Hors périmètre : les services tiers (ntfy, Microsoft 365, Moodle, Tailscale) et ton
propre serveur mal configuré.

## Bonnes pratiques côté utilisateur

- Garde les jetons (calendrier, ntfy, agent) hors de `config.toml` : ils vont dans le
  dossier `secrets/` à côté de la config.
- Ne partage jamais les fichiers de `secrets/` ni une sauvegarde non chiffrée.
- Expose Helvyx seulement via HTTPS (Tailscale ou reverse proxy), jamais en clair sur
  Internet.
- Helvyx garde les mots de passe CalDAV et WebDAV dans `data/source-secrets/`, un fichier
  privé par source ; ne partage jamais ce dossier.
