# Ajouter une source

Le moteur de synchro ne connaît que `IncomingItem`. Une source ne fait que
traduire un format externe (API, fichier, flux) vers cette structure. C'est pour
ça qu'ajouter une source ne demande **aucune** modification de la base, de l'API
ou de l'UI.

## Le contrat

```rust
pub trait SourceFetcher: Send + Sync {
    fn kind(&self) -> &'static str;
    async fn fetch(&self) -> Result<Fetched>;
}

// None = 304 Not Modified ; `complete: false` = rien ne sera retiré.
pub struct Fetched {
    pub items: Option<Vec<IncomingItem>>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub complete: bool,
    pub keep: Vec<String>,     // entrées illisibles dont l'identifiant est connu
    pub unreadable: usize,
    pub skipped: Vec<String>,  // fichiers non importés, avec la raison
    pub notice: Option<String>, // pourquoi la lecture s'est arrêtée avant la fin
}
```

`fetch()` doit être :

- **idempotent** : mêmes données → mêmes `external_id` ;
- **conditionnel si possible** : si le serveur répond `304 Not Modified`, renvoyer
  `items: None` (le moteur ne touche à rien et ne supprime rien). Sinon renvoyer
  `ETag` / `Last-Modified` pour la prochaine fois, stockés dans `sources`
  (`http_etag`, `http_last_modified`) seulement si la synchro s'est bien passée.
  Une correction du parseur ne s'applique pas à un flux inchangé (304) : vider
  ces deux champs, sinon elle attend la prochaine modification du flux ;
- **borné** : temps, taille de la réponse et nombre d'éléments ;
- **tolérant** : ignorer un élément invalide plutôt que faire échouer tout le
  lot (logger un `warn`).

## Règles de sécurité

Une adresse vient de l'utilisateur, une réponse vient d'un inconnu.

- **Jamais de `reqwest::Client::new()`.** Passer par `Feed::download()` (flux
  avec 304) ou `client()` + `read_bounded()`, dans `sources/ics.rs`. Ils
  refusent les adresses privées, aussi derrière un nom public, et bornent le
  temps et la taille.
- **Un secret va dans le champ `password`** de `SourceInput`. `manage::add` le
  range dans `source-secrets/<id>` (mode 600), et `dav_secret::full_config` le
  rend au `fetcher` seulement. Avec un secret : `Policy::none()` pour les
  redirections, et `https://` obligatoire.
- **Ni adresse, ni secret** dans un élément, un journal ou une erreur. Une
  erreur de `reqwest` passe par `describe()`.
- **Seuls les liens http(s)** sont gardés, et le HTML devient du texte.
- **Pas de SQL** : une source ne fait que des `IncomingItem`.

## Recette en 5 étapes

### 1. Regarder si un type existant suffit

Un nouveau **format** du même service n'est pas un nouveau type. JSON Feed est
un flux : `RssFeed::fetch` (`sources/rss.rs`) choisit le lecteur au premier
caractère de la réponse, et le reste ne change pas.

```rust
let mut items = match body.trim_start_matches('\u{feff}').trim_start() {
    json if json.starts_with('{') => parse_json(json)?,
    _ => parse(&body)?,
};
```

`parse_json` remplit la même structure `Entry` que RSS et Atom. Nettoyage,
limites et contrôle des liens restent donc à un seul endroit, et il n'y a ni
carte, ni migration.

### 2. Le fichier de la source

Le modèle à copier dépend du service :

| Service | Modèle |
|---|---|
| Un flux public | `sources/rss.rs` |
| Une API avec un jeton | `sources/forge.rs` (GitHub, GitLab) |
| Un serveur WebDAV ou CalDAV | `sources/caldav.rs` |

Conventions :

- `kind()` retourne exactement la chaîne stockée en base et utilisée dans le
  registre.
- La configuration vient de la colonne `sources.config` (JSON). Un champ ajouté
  plus tard a besoin de `#[serde(default)]`.
- `external_id` ne change jamais pour un même élément. S'il y a deux sortes
  d'éléments, un préfixe les sépare (`gitlab:issue:5`, `gitlab:mr:5`).
- Pas de `unwrap()` sur une donnée externe.
- Lire une grande liste sans tout garder en mémoire : voir `First` dans
  `sources/rss.rs`.

### 3. Enregistrer le type

Chaque endroit qui liste les types :

| Fichier | Quoi |
|---|---|
| `sources/mod.rs` | `KINDS` et `fetcher` |
| `manage.rs` | `checked_config`, `replace`, `kind_label`, `to_view` |
| `core/src/syncerr.rs` | `words`, et le conseil pour 401 et 403 |

`helvyx source kinds` et `POST /api/sources` suivent. La carte de l'assistant
est à part, dans la page. Les événements disparus ne sont retirés que pour
`ics` et `caldav`, qui donnent toujours l'agenda complet.

### 4. Tester

Les tests utilisent le faux serveur `sources::ics::fake` ; aucun compte réel.
À couvrir, en plus du parseur :

- une redirection vers un autre serveur est refusée, et **cet autre serveur ne
  reçoit rien** ;
- une adresse privée est refusée sans `allow_private_ics` ;
- le secret n'est ni dans une erreur, ni dans un élément, ni dans
  `sources.config` ;
- 401, réponse illisible et réponse trop grande donnent un message clair
  (`syncerr::explain`).

### 5. Documenter

- `docs/guides/ADDING-A-SOURCE.md` : seulement si la recette change.
- `docs/comprendre/ARCHITECTURE.md` : si la source a un comportement particulier
  (pagination, OAuth, delta).
- `README.md` : la ligne d'état.

## Cas Microsoft Graph

C'est la source la plus complexe ; elle mérite son propre module
`crates/ingest/src/sources/graph/` avec :

| Fichier | Rôle |
|---|---|
| `mod.rs` | `GraphSource`, orchestration, `SourceFetcher` |
| `auth.rs` | device-code flow, refresh token, cache |
| `mail.rs` | `/me/messages` (ou `/users/{id}/messages`), `$select`, `$top`, `$skiptoken` |
| `calendar.rs` | `/me/calendarView?startDateTime=&endDateTime=` |
| `teams.rs` | canaux, messages (`/teams/{id}/channels/{id}/messages`) |
| `sharepoint.rs` | drives, delta (`/drives/{id}/root/delta`) |
| `graph.rs` | client HTTP commun : 429/Retry-After, backoff, erreurs |

Points durs à prévoir :

- **Consentement** : le tenant scolaire peut exiger un admin. Si
  `AADSTS65001` ou « Need admin approval », basculer sur ICS + liens de partage.
- **Scopes** : demander le minimum (`Mail.Read`, `Calendars.Read`,
  `Files.Read.All`, `Chat.Read`) et documenter pourquoi.
- **Tokens** : jamais dans les logs. Stockage chiffré dans `secrets`, avec le
  refresh token et l'expiration. Un service worker de rafraîchissement doit
  tourner avant expiration.
- **Pagination** : suivre `@odata.nextLink` jusqu'à épuisement, avec une borne
  (par ex. 50 pages) pour éviter une boucle.
- **Delta** : utiliser `deltaLink` pour ne récupérer que les changements ;
  stocker le lien dans `sources.config`.
- **HTML** : convertir le corps Outlook en Markdown ou texte, jamais l'injecter
  tel quel dans l'UI.
- **Identifiants stables** : `external_id` = `id` Graph (ou
  `internetMessageId`), pas le sujet.

## Cas Moodle

Deux options, dans cet ordre :

1. **Flux ICS** (déjà supporté) : cours, devoirs datés, événements. C'est peu
   de données mais c'est fiable et sans scraping.
2. **API web** : Moodle expose `webservice/rest/server.php` avec un token, mais
   l'école doit l'autoriser. Ne pas scraper la page de login (2FA, CGU).

## Checklist avant commit

- [ ] `cargo check --workspace --all-targets` sans avertissement
- [ ] `cargo test --workspace` vert
- [ ] `helvyx source kinds` affiche la nouvelle source
- [ ] la source s'ajoute (`POST /api/sources`), puis `helvyx sync` fonctionne
- [ ] un second `helvyx sync` affiche `inchangés`
- [ ] aucune donnée sensible dans les logs ni dans le dépôt
- [ ] docs mises à jour si nécessaire
