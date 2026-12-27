# Widget : tâches et agenda du jour dans la barre

Un script affiche ta journée dans Waybar (Linux, NixOS), dans Noctalia ou dans la barre de menus de macOS avec SwiftBar. Il lit Helvyx
et ne modifie rien. Il lui faut Python 3.9 ou plus, sans rien d'autre à installer.

| Ce que tu vois | Classe CSS | Quand |
|---|---|---|
| `2 tâches · 14:00` | `normal` | des tâches dues aujourd'hui, puis l'heure du prochain événement (ou de celui en cours) ; s'il n'en reste pas d'autre, celui commencé un autre jour, avec sa date : `21.12 23:00` |
| `Agenda` | `normal` | aujourd'hui, seulement des événements sur la journée entière ou déjà terminés |
| `Rien de prévu` | `empty` | aucune tâche ni événement aujourd'hui |
| `1 en retard · 2 tâches` | `late` | au moins une tâche en retard, « gardée en retard » comprise |
| `Helvyx inaccessible` ou `Helvyx : erreur` | `offline` | le serveur ne répond pas, ou répond mal |
| `Helvyx : jeton refusé` | `auth` | le jeton est faux ou révoqué |
| `Helvyx : réglage` | `config` | le fichier manque, est incomplet ou lisible par d'autres |

Le détail (En retard, À faire, Agenda) s'ouvre au survol dans Waybar, au clic dans SwiftBar.

## 1. Donner l'accès

Le widget utilise le jeton en lecture seule de [SERVER.md](../exploitation/SERVER.md#accès-lecture-seule-pour-un-agent-ia-6).
**Il n'y en a qu'un :** `helvyx agent token` remplace l'ancien. Si un agent IA l'utilise déjà, donne-lui aussi le nouveau.
Ce jeton peut lire presque toutes tes données, pas seulement la journée.

1. Crée le fichier, lisible par toi seul :
   ```bash
   mkdir -p ~/.config/helvyx
   [ -e ~/.config/helvyx/widget.conf ] || install -m 600 /dev/null ~/.config/helvyx/widget.conf
   ```
2. Ouvre-le dans ton éditeur et écris ces deux lignes :
   ```ini
   url = https://helvyx.example.org
   token = <ton jeton>
   ```
3. Essaie, depuis le dossier du dépôt :
   ```bash
   scripts/widget/helvyx_widget.py
   ```

Prends l'adresse en HTTPS. En `http://`, le jeton passe en clair sur le réseau : garde-le pour la même machine.
Le widget joint Helvyx directement et ignore les variables de proxy (`http_proxy`…) : un proxy pourrait lire le jeton.
Les variables `HELVYX_WIDGET_URL` et `HELVYX_WIDGET_TOKEN` passent avant le fichier ; `HELVYX_WIDGET_CONFIG` donne un
autre chemin de fichier.

## 2. Waybar

Copie le script :

```bash
install -Dm 755 scripts/widget/helvyx_widget.py ~/.local/bin/helvyx-widget
```

Dans la configuration de Waybar, ajoute `"custom/helvyx"` à une liste de modules, puis ce bloc :

```json
"custom/helvyx": {
  "exec": "$HOME/.local/bin/helvyx-widget",
  "return-type": "json",
  "interval": 300,
  "on-click": "xdg-open https://helvyx.example.org"
}
```

N'ajoute pas `"escape": true` : le script protège déjà les titres. Pour le style :

```css
#custom-helvyx.late { color: #ff6f66; }
#custom-helvyx.offline, #custom-helvyx.auth, #custom-helvyx.config { opacity: .6; }
```

### NixOS

Avec Home Manager, garde le script à côté de ta configuration :

```nix
programs.waybar.settings.mainBar."custom/helvyx" = {
  exec = "${pkgs.python3}/bin/python3 ${./helvyx_widget.py}";
  return-type = "json";
  interval = 300;
};
```

N'écris jamais le jeton dans un fichier `.nix` : tout le monde peut lire le Nix store. Laisse-le dans `widget.conf`,
ou utilise `sops-nix` ou `agenix` avec `HELVYX_WIDGET_CONFIG`.

## 3. SwiftBar (macOS)

Copie le script dans le dossier des plugins de SwiftBar sous le nom `helvyx.5m.py` (`5m` : toutes les 5 minutes) et
rends-le exécutable. SwiftBar est reconnu tout seul. Le fichier de réglage est le même.

Pas encore essayé sur un Mac : seule la sortie du script a été vérifiée.

## 4. Noctalia

Le dossier `scripts/widget/noctalia/` est un plugin pour la barre Noctalia. Il affiche la journée dans la barre, avec un aperçu au survol
et un petit panneau au clic.
Fais d'abord l'étape 1, puis depuis le dossier du dépôt :

```bash
install -Dm 755 scripts/widget/helvyx_widget.py ~/.local/bin/helvyx-widget
mkdir -p ~/.local/share/noctalia/plugins/helvyx
cp -r scripts/widget/noctalia/. ~/.local/share/noctalia/plugins/helvyx/
noctalia msg plugins enable local/helvyx
```

Ajoute ensuite le widget « Helvyx » à ta barre. Dans les réglages du **plugin**, mets l'adresse de ton Helvyx (elle
commence par `https://` ou `http://`). Sans adresse, le panneau s'affiche mais ses liens sont désactivés.

- **Dans la barre** : le H et « Helvyx ». Quand quelque chose attend (« À décider » ou « Gardées en retard »),
  « Helvyx · 2 » en rouge.
- **Au survol** : « Helvyx » et la date, le prochain événement, « À décider », « Gardées en retard » et « À faire ».
  Trois lignes par rubrique, puis « et N autres ».
- **Au clic** : le panneau s'ouvre sous la barre ; un second clic le ferme. Il ressemble à la page Aujourd'hui :
  la date, les rubriques « À décider », « Gardées en retard », « À faire » et « Agenda », même quand la journée est vide.
  Une ligne ouvre l'élément dans Helvyx. En bas : Aujourd'hui, Tâches, Agenda, Boîte. La flèche en haut actualise.
- **Thème** (réglage du plugin) : automatique (suit le mode clair ou sombre de Noctalia), Noir ou Blanc.
- Il a les couleurs et les polices du style Rétro-futurisme de l'app (Gugi pour le nom et le jour, Figtree pour le texte,
  licences OFL), gardées dans `noctalia/fonts/`.
- Le panneau montre d'abord les données déjà lues, puis les relit. La barre relit toutes les 5 minutes.
- Il ne modifie rien : on ne peut pas cocher une tâche.

Pour mettre à jour, recopie le script **et** le dossier avec les commandes ci-dessus.
Si tu avais déjà le plugin, remets l'adresse, cette fois dans les réglages du **plugin**.
Vérifier le plugin sans Noctalia : `lua scripts/widget/test_noctalia.lua`.

## Limites

- Le jour et les heures suivent le fuseau de ton ordinateur, comme dans la page Aujourd'hui.
- Un événement commencé un autre jour reste affiché jusqu'à sa fin.
- Un agenda que tu as masqué dans Helvyx apparaît quand même : ce choix est gardé dans ton navigateur, pas sur le serveur.
- Une tâche avec un rappel « Me rappeler » à venir n'apparaît pas avant l'heure du rappel.
- Terminer une tâche depuis la barre n'est pas possible : le jeton est en lecture seule.

Vérifier le script sans serveur : `scripts/widget/helvyx_widget.py --self-check`.
