# Outlook / Microsoft 365

Deux comptes sont concernés :

| Compte | Adresse | Usage |
|---|---|---|
| École | `<adresse école>` | Outlook, Teams, SharePoint du cours |
| Travail | `<adresse travail>` | Outlook, Teams, SharePoint travail |

Deux chemins, à choisir par compte. Le premier marche tout de suite ; le second
donne les mails, Teams et fichiers, mais dépend du consentement Entra.

---

## A. Calendrier par flux ICS (immédiat, sans admin)

Donne les événements Outlook dans Helvyx, sans autorisation spéciale.

1. Ouvre <https://outlook.office.com> avec le compte concerné.
2. **Paramètres** (roue) → **Calendrier** → **Calendriers partagés**
   → **Publier un calendrier**.
3. Choisis le calendrier, **Publier**, puis copie le lien **ICS**.
4. Ajoute-le en local (le lien est un secret, ne le colle pas dans le chat) :

```bash
helvyx source add-ics "Outlook école" "<lien ICS>" --category École
helvyx source add-ics "Outlook travail" "<lien ICS>" --category Travail
helvyx sync
```

Limites : pas de mails, pas de pièces jointes, pas de Teams/SharePoint. Le
calendrier est en lecture seule et se met à jour à chaque synchro Helvyx.
Si l'administration interdit la publication, ce chemin est fermé : passe au B.

### B.0 Si Entra ne marche pas

C'est le cas le plus fréquent avec un tenant scolaire :

- « Inscriptions d'applications » absent ou grisé ;
- consentement administrateur impossible ;
- `AADSTS65001` (consentement requis) au moment du device-code.

Dans ce cas, **ne bloque pas** : garde les calendriers ICS et récupère les
fichiers autrement.

- **SharePoint / OneDrive** : dans le navigateur, ouvre la bibliothèque
  `travail`, bouton **Synchroniser** → le dossier apparaît dans l'explorateur
  Windows/Files. Puis :
  ```bash
  helvyx source add-local "SharePoint travail" "$HOME/OneDrive - travail/..." --category Travail
  helvyx sync
  ```
  Les PDF, Word et notes sont ingérés avec leur format d'origine.
- **Mails** : sans Graph, ils ne sont pas ingérés. Une règle Outlook peut les
  copier dans un dossier synchronisé si tu en as vraiment besoin.
- **Teams** : sans Graph, les messages ne sont pas ingérés.

---

## B. Microsoft Graph (mails, Teams, SharePoint)

Il faut une **inscription d'application** dans Entra ID. C'est gratuit, mais le
tenant scolaire peut exiger l'accord d'un administrateur.

### B.1 Vérifier l'accès

1. <https://portal.azure.com> avec le compte concerné.
2. **Microsoft Entra ID** → **Inscriptions d'applications**
   (*App registrations*).
3. Si la page est absente ou affiche « vous n'avez pas la permission » :
   Graph est bloqué pour ce tenant → reste sur ICS.

### B.2 Créer l'application (une par tenant)

1. **Nouvelle inscription** → nom `Helvyx` → comptes de cet annuaire
   uniquement → **Inscrire**.
2. Note :
   - **ID d'application (client)** ;
   - **ID d'annuaire (tenant)**.
   Ces deux identifiants ne sont pas des secrets, mais ne les publie pas.
3. **Authentification** → **Autoriser les flux de client public**
   (*Allow public client flows*) → **Oui** → Enregistrer.
   C'est ce qui permet le device-code, sans mot de passe dans Helvyx.
4. **Autorisations d'API** → **Microsoft Graph** → **Autorisations déléguées** :
   - `Mail.Read`
   - `Calendars.Read`
   - `Files.Read.All`
   - `Chat.Read`
5. **Accorder le consentement de l'administrateur** (bouton). Si grisé :
   demande à l'admin, ou reste sur ICS.

### B.3 Ce qu'il faut transmettre

Pour chaque compte :

- l'adresse (déjà connue) ;
- l'**ID client** et l'**ID tenant** ;
- le résultat du consentement admin (accordé / refusé / en attente).

Ensuite Helvyx affiche un code, tu ouvres <https://microsoft.com/devicelogin>,
tu colles le code et tu approuves. Le refresh token est stocké côté serveur,
jamais dans Git.

---

## Ce qui est déjà fait

- Moodle école : flux ICS connecté (4 événements, vacances et rendus).
- Adresses Outlook : connues, en attente du choix A ou B.
