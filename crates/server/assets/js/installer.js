  // ---------- Installer and source setup wizard ----------
  const INSTALLER_TABS = [["agendas", t("Agendas")], ["mail", t("Mail & Messages")], ["fichiers", t("Notes & Fichiers")], ["flux", t("Flux")], ["rapide", t("Installation rapide")]];
  const RELIABILITY = { high: t("Fiable"), self: t("À héberger toi-même"), fallback: t("Solution de repli") };
  // A method without `kind` is a guide only: nothing to connect from here.
  const method = (label, kind, level, steps, placeholder = "") => ({ label, kind, level, steps, placeholder });
  const secretLink = t("Ce lien est secret : ne le partage pas. Helvyx ne le réaffiche jamais.");
  const PROVIDERS = [
    { id: "outlook", tab: "agendas", name: "Outlook / Microsoft 365", hint: t("Agenda pro ou perso"), methods: [
      method(t("Lien ICS"), "ics", "high", [t("Ouvre Outlook sur le web."), t("Paramètres → Calendrier → Calendriers partagés → « Publier un calendrier »."), t("Choisis « Tous les détails », publie, puis copie le lien ICS."), secretLink], "https://outlook.office365.com/…/calendar.ics"),
      method("DavMail (CalDAV)", "caldav", "self", [t("Utile quand la publication ICS est bloquée par ton organisation."), t("Installe DavMail sur la machine de Helvyx et mets allow_private_ics = true dans config.toml. Sur une autre machine, il lui faut une adresse HTTPS."), t("Colle l’adresse CalDAV du calendrier, ton identifiant et ton mot de passe.")], "http://127.0.0.1:1080/users/toi@exemple.net/calendar/"),
    ] },
    { id: "google", tab: "agendas", name: "Google Calendar", hint: t("Adresse secrète iCal"), methods: [
      method(t("Lien ICS"), "ics", "high", [t("Ouvre Google Agenda sur ordinateur."), t("Paramètres → clique sur ton agenda → « Intégrer l’agenda »."), t("Copie « Adresse secrète au format iCal »."), secretLink], "https://calendar.google.com/calendar/ical/…/basic.ics"),
    ] },
    { id: "icloud", tab: "agendas", name: "Apple iCloud", hint: t("Calendrier Apple"), methods: [
      method(t("Lien public (ICS)"), "ics", "high", [t("Ouvre l’app Calendrier (iPhone, Mac ou icloud.com)."), t("Partage le calendrier et active « Calendrier public »."), t("Copie le lien webcal://. Toute personne qui a ce lien peut lire l’agenda.")], "webcal://p00-caldav.icloud.com/published/…"),
      method("CalDAV", "caldav", "fallback", [t("Crée un « mot de passe pour application » sur account.apple.com."), t("Il faut l’adresse exacte de la collection CalDAV, difficile à trouver : préfère le lien public."), t("Saisis ton identifiant Apple et ce mot de passe d’application.")], "https://pXX-caldav.icloud.com/…/calendars/…/"),
    ] },
    { id: "proton", tab: "agendas", name: "Proton", hint: "Proton Calendar", methods: [
      method(t("Lien ICS"), "ics", "high", [t("Ouvre Proton Calendar sur le web."), t("Paramètres → Calendriers → ton calendrier → « Partager avec n’importe qui via un lien »."), t("Choisis « Tous les détails », puis copie le lien."), secretLink], "https://calendar.proton.me/api/calendar/v1/url/…"),
    ] },
    { id: "moodle", tab: "agendas", name: "Moodle", hint: t("Échéances de formation"), methods: [
      method(t("Lien ICS"), "ics", "high", [t("Dans Moodle, ouvre le Calendrier."), t("« Exporter le calendrier » → choisis les événements et la période."), t("« Obtenir l’URL du calendrier », puis copie le lien."), secretLink], "https://moodle.exemple.org/calendar/export_execute.php?…"),
      method(t("Flux RSS"), "rss", "fallback", [t("Ouvre le forum ou les annonces du cours."), t("Copie l’adresse du flux RSS (s’il est activé par ton établissement)."), t("Tu reçois les annonces, pas les échéances.")], "https://moodle.exemple.org/rss/file.php/…"),
    ] },
    { id: "davmail", tab: "agendas", name: "DavMail", hint: t("Passerelle Exchange"), methods: [
      method("CalDAV", "caldav", "self", [t("Lance DavMail avec accès à ton compte Exchange ou Office 365."), t("Sur la machine de Helvyx : mets allow_private_ics = true dans config.toml. Sur une autre machine : publie-le en HTTPS."), t("Colle l’adresse du calendrier et tes identifiants.")], "http://127.0.0.1:1080/users/toi@exemple.net/calendar/"),
    ] },
    { id: "nextcloud-cal", tab: "agendas", name: t("Nextcloud (agenda)"), hint: "CalDAV", methods: [
      method("CalDAV", "caldav", "high", [t("Dans Nextcloud : Paramètres → Sécurité → crée un mot de passe d’application."), t("Dans Agenda, ouvre le menu du calendrier → « Copier le lien privé »."), t("Colle l’adresse, ton identifiant et le mot de passe d’application.")], "https://cloud.exemple.net/remote.php/dav/calendars/toi/personal/"),
    ] },
    { id: "fastmail", tab: "agendas", name: "Fastmail", hint: "CalDAV", methods: [
      method("CalDAV", "caldav", "high", [t("Dans Fastmail : Paramètres → Confidentialité → Mots de passe d’application → « Générer »."), t("L’identifiant est ton adresse Fastmail complète."), t("L’adresse se termine par le nom du calendrier.")], "https://caldav.fastmail.com/dav/calendars/user/toi@exemple.net/…/"),
    ] },
    { id: "radicale", tab: "agendas", name: "Radicale", hint: "CalDAV", methods: [
      method("CalDAV", "caldav", "self", [t("Ouvre ton Radicale dans un navigateur : la page liste tes calendriers."), t("Clique sur le calendrier et copie l’adresse affichée dans la page, pas celle du navigateur."), t("Saisis ton utilisateur et ton mot de passe Radicale.")], "https://radicale.exemple.net/toi/agenda/"),
    ] },
    { id: "caldav", tab: "agendas", name: t("Autre serveur CalDAV"), hint: "CalDAV", methods: [
      method("CalDAV", "caldav", "self", [t("Cherche l’adresse du calendrier dans l’aide du serveur ou sur sa page web."), t("Colle l’adresse, ton identifiant et ton mot de passe."), t("Teste : une erreur 404 veut dire que ce n’est pas l’adresse d’un calendrier.")], "https://dav.exemple.net/calendriers/toi/perso/"),
    ] },
    { id: "gmail", tab: "mail", name: "Gmail", hint: t("Dates reçues par mail"), methods: [
      method(t("Agenda Google (ICS)"), "ics", "high", [t("Gmail ajoute les réservations et invitations à Google Agenda (réglage « Événements provenant de Gmail »)."), t("Dans Google Agenda : Paramètres → ton agenda → « Intégrer l’agenda »."), t("Copie « Adresse secrète au format iCal »."), secretLink], "https://calendar.google.com/calendar/ical/…/basic.ics"),
      method(t("Transfert / IMAP (guide)"), null, "fallback", [t("Helvyx ne lit pas encore les boîtes mail."), t("Pour une date reçue par mail : ajoute-la à Google Agenda, elle arrivera par le lien ICS."), t("Pour une pièce jointe : enregistre-la dans un dossier que Helvyx lit (onglet Notes & Fichiers).")]),
    ] },
    { id: "proton-mail", tab: "mail", name: "Proton Mail", hint: "Proton Bridge", methods: [
      method(t("Guide Bridge"), null, "fallback", [t("Proton Bridge donne un accès IMAP local à un logiciel de mail ; Helvyx ne lit pas encore les mails."), t("Connecte plutôt ton Proton Calendar (onglet Agendas)."), t("Enregistre les pièces jointes utiles dans un dossier que Helvyx lit.")]),
    ] },
    { id: "obsidian", tab: "fichiers", name: "Obsidian", hint: t("Ton coffre de notes"), methods: [
      method(t("Dossier local"), "local", "high", [t("Mets ton coffre sur la machine qui héberge Helvyx."), t("Autorise son dossier parent dans config.toml : [sources] local_roots."), t("Choisis le dossier ci-dessous.")]),
      method("Syncthing", "local", "self", [t("Installe Syncthing sur ton appareil et sur le serveur."), t("Partage le coffre vers un dossier autorisé du serveur (local_roots)."), t("Choisis ce dossier ci-dessous : les notes suivent toutes seules.")]),
      method("WebDAV", "webdav", "fallback", [t("Si ton coffre est sur un cloud WebDAV, crée un mot de passe d’application."), t("Colle l’adresse du dossier du coffre."), t("Helvyx lit au plus 40 fichiers .md, .txt ou .pdf (4 Mo chacun).")], "https://cloud.exemple.net/remote.php/dav/files/toi/Coffre/"),
    ] },
    { id: "nextcloud", tab: "fichiers", name: "Nextcloud / WebDAV", hint: t("Fichiers en ligne"), methods: [
      method("WebDAV", "webdav", "high", [t("Crée un mot de passe d’application (Paramètres → Sécurité)."), t("Copie l’adresse WebDAV du dossier à lire."), t("Helvyx lit au plus 40 fichiers .md, .txt ou .pdf (4 Mo chacun).")], "https://cloud.exemple.net/remote.php/dav/files/toi/Documents/"),
    ] },
    { id: "local", tab: "fichiers", name: t("Dossier local"), hint: t("Sur le serveur"), methods: [
      method(t("Dossier"), "local", "high", [t("Autorise le dossier dans config.toml : [sources] local_roots."), t("Redémarre Helvyx si tu viens de modifier la configuration."), t("Choisis le dossier ci-dessous.")]),
    ] },
    { id: "rss", tab: "flux", name: t("Flux RSS / Atom"), hint: t("Actus, blogs, annonces"), methods: [
      method(t("Adresse du flux"), "rss", "high", [t("Sur le site, cherche le lien « RSS » ou « Atom »."), t("Copie l’adresse du flux (elle finit souvent par .xml, /feed ou /rss)."), t("Colle-la ci-dessous et teste.")], "https://exemple.org/feed.xml"),
    ] },
    { id: "github", tab: "flux", name: "GitHub", hint: t("Tickets et demandes qui te sont assignés"), methods: [
      method(t("Jeton d’accès"), "github", "high", [t("Sur GitHub : Settings → Developer settings → Personal access tokens → Fine-grained tokens."), t("Choisis tes dépôts, puis donne l’accès « Read-only » à Issues et Pull requests, rien d’autre."), t("Copie le jeton. Helvyx lit seulement, et ne le réaffiche jamais.")]),
    ] },
    { id: "gitlab", tab: "flux", name: "GitLab", hint: t("Tickets et demandes qui te sont assignés"), methods: [
      method(t("Jeton d’accès"), "gitlab", "high", [t("Sur GitLab : Preferences → Access tokens."), t("Crée un jeton avec le seul droit read_api."), t("Copie le jeton. Helvyx lit seulement, et ne le réaffiche jamais.")], "https://gitlab.com/"),
    ] },
  ];

  const QUICK_STEPS = `<ol class="guide-steps">
    <li>${t("Sur ton téléphone, ouvre l’adresse de Helvyx et connecte-toi.")}</li>
    <li>${t("Android (Chrome) : menu ⋮ → « Ajouter à l’écran d’accueil ». iPhone (Safari) : Partager → « Sur l’écran d’accueil ».")}</li>
    <li>${t("Ajoute un premier agenda (onglet Agendas), puis un dossier de notes (onglet Notes &amp; Fichiers).")}</li>
    <li>${t("Active les rappels dans Réglages → Notifications, puis envoie une notification test.")}</li>
  </ol>`;

  // An older server has no such route (405). An empty request is refused (400) before anything is contacted.
  let canDiscover = null;
  const discoverReady = () => (canDiscover ??= api("/api/sources/discover", { method: "POST", body: "{}" }).then(() => true, (failure) => failure.status === 400));

  async function openInstallerWizard(tab = "agendas") {
    document.querySelector("dialog.installer-dialog")?.remove();
    const [folders] = await Promise.all([
      optionalApi("/api/sources/folders").catch(() => null),
      loadCategories(),
    ]);
    const dialog = document.createElement("dialog");
    dialog.className = "installer-dialog source-dialog";
    dialog.setAttribute("aria-labelledby", "installerTitle");
    dialog.innerHTML = `<header class="dialog-head"><div><h2 id="installerTitle">${t("Assistant d’installation &amp; sources")}</h2><p>${t("Choisis un service, suis les étapes, teste, puis ajoute.")}</p></div>
        <button class="btn btn-icon btn-quiet" type="button" aria-label="${t("Fermer")}" data-close>${icons.close}<span>${t("Fermer")}</span></button></header>
      <div class="installer-tabs" role="tablist" aria-label="${t("Type de source")}">${INSTALLER_TABS.map(([id, label]) => `<button type="button" role="tab" data-tab="${id}">${label}</button>`).join("")}</div>
      <div class="dialog-body">
        <div class="provider-grid"></div>
        <div class="installer-detail"></div>
      </div>`;
    document.body.appendChild(dialog);
    const grid = dialog.querySelector(".provider-grid");
    const detail = dialog.querySelector(".installer-detail");

    const showMethod = (provider, index) => {
      const chosen = provider.methods[index];
      detail.querySelectorAll(".method-pill").forEach((pill, i) => pill.setAttribute("aria-pressed", String(i === index)));
      const body = detail.querySelector(".method-body");
      const account = chosen.kind === "caldav" || chosen.kind === "webdav";
      const forge = chosen.kind === "github" || chosen.kind === "gitlab"; // a token; the address of GitHub is fixed
      const folderOptions = (folders?.folders || []).map((folder) => `<option value="${esc(folder.path)}">${esc(folder.label)}</option>`).join("");
      body.innerHTML = `<span class="reliability-badge is-${chosen.level}">${RELIABILITY[chosen.level]}</span>
        <ol class="guide-steps">${chosen.steps.map((step) => `<li>${esc(step)}</li>`).join("")}</ol>
        ${chosen.kind ? `<form class="task-form installer-form" novalidate>
          <div class="form-grid">
            <label class="form-field">${t("Nom")}<input name="name" maxlength="80" required value="${esc(provider.name)}" autocomplete="off"></label>
            <label class="form-field">${t("Catégorie (facultative)")}<input name="category" maxlength="40" list="installerCategories" autocomplete="off"></label>
          </div>
          <datalist id="installerCategories">${allCategories().map((name) => `<option value="${esc(name)}">`).join("")}</datalist>
          ${chosen.kind === "local"
            ? folderOptions
              ? `<label class="form-field">${t("Dossier")}<select name="path">${folderOptions}</select></label>`
              : `<p class="settings-source-detail">${t("Aucun dossier autorisé sur le serveur. Ajoute")} <code>[sources] local_roots = ["/chemin"]</code> ${t("dans")} <code>config.toml</code>${t(", puis redémarre Helvyx.")}</p>`
            : forge
            ? `${chosen.kind === "gitlab" ? `<label class="form-field">${t("Adresse du serveur (vide : gitlab.com)")}<input name="url" type="url" inputmode="url" autocomplete="off" spellcheck="false" placeholder="${esc(chosen.placeholder)}"></label>` : ""}
              <label class="form-field">${t("Jeton d’accès (lecture seule)")}<input name="password" type="password" autocomplete="new-password" spellcheck="false"></label>`
            : `<label class="form-field">${t("Adresse")}<input name="url" type="${account ? "url" : "password"}" inputmode="url" autocomplete="off" spellcheck="false" placeholder="${esc(chosen.placeholder)}"></label>
              ${account ? `<div class="form-grid"><label class="form-field">${t("Identifiant")}<input name="username" autocomplete="off"></label><label class="form-field">${t("Mot de passe d’application")}<input name="password" type="password" autocomplete="new-password"></label></div>` : ""}`}
          ${chosen.kind === "caldav" ? '<div class="discover" hidden></div>' : ""}
          <p class="test-result" role="status" hidden></p>
          <div class="form-actions"><button class="btn" type="button" data-test>${t("Tester la connexion")}</button><button class="btn btn-primary" type="submit">${icons.check}<span>${t("Ajouter et synchroniser")}</span></button></div>
        </form>` : ""}`;
      const form = body.querySelector("form");
      if (!form) return;
      const result = form.querySelector(".test-result");
      const report = (ok, message) => {
        result.hidden = false;
        result.className = `test-result ${ok ? "is-ok" : "is-err"}`;
        result.textContent = message;
      };
      // Returns { config } with only the fields this kind needs, or null after saying what is missing.
      const read = () => {
        const value = (name) => String(form.elements[name]?.value || "").trim();
        if (chosen.kind === "local") return value("path") ? { path: value("path") } : void report(false, t("Aucun dossier disponible : configure local_roots sur le serveur."));
        const url = value("url");
        const scheme = { ics: /^(https|webcal|webcals):\/\//i, rss: /^https?:\/\//i, caldav: /^(https:\/\/|http:\/\/(127\.|\[::1\]))/i }[chosen.kind] || /^https:\/\//i;
        if (!(forge && !url) && !scheme.test(url)) return void report(false, t("L’adresse doit commencer par https://{0}.", [chosen.kind === "ics" ? t(" ou webcal://") : ""]));
        if (forge) {
          const token = value("password");
          return token ? { ...(url ? { url } : {}), password: token } : void report(false, t("Colle le jeton d’accès."));
        }
        if (!account) return { url };
        const username = value("username");
        const password = String(form.elements.password.value);
        if (!username || !password) return void report(false, t("Saisis l’identifiant et le mot de passe."));
        return { url, username, password };
      };
      const busy = async (button, label, run) => {
        const old = button.innerHTML;
        button.disabled = true;
        button.textContent = label;
        try { await run(); } catch (failure) { report(false, failure.status === 404 ? t("Ce serveur ne sait pas encore le faire : mets Helvyx à jour.") : failure.message); }
        button.disabled = false;
        button.innerHTML = old;
      };
      let passed = ""; // the values of the last test that worked: adding them needs no second test
      const tryOut = async (config) => {
        const test = await api("/api/sources/test", { method: "POST", body: JSON.stringify({ kind: chosen.kind, config }) });
        const sample = test.sample_titles?.length ? ` ${t("Par exemple : {0}.", [test.sample_titles.slice(0, 3).join(", ")])}` : "";
        report(test.ok, test.ok ? t("Connexion réussie : {0} trouvé{1}.{2}", [plural(test.count, "élément"), test.count > 1 ? "s" : "", sample]) : [test.message, test.detail].filter(Boolean).join(" "));
        passed = test.ok ? JSON.stringify(config) : "";
      };
      form.querySelector("[data-test]").addEventListener("click", (event) => {
        const config = read();
        if (!config) return;
        result.hidden = true;
        busy(event.currentTarget, t("Test en cours…"), () => tryOut(config));
      });
      const discover = form.querySelector(".discover");
      if (discover) discoverReady().then((ready) => {
        if (!ready || !discover.isConnected) return;
        discover.hidden = false;
        discover.innerHTML = `<button class="btn" type="button">${t("Trouver mes agendas")}</button><p class="field-hint">${t("Avec l’adresse du serveur, ton identifiant et ton mot de passe, Helvyx liste tes calendriers.")}</p><div data-found></div>`;
        const found = discover.querySelector("[data-found]");
        found.addEventListener("change", (event) => { form.elements.url.value = event.target.value; });
        discover.querySelector("button").addEventListener("click", (event) => {
          const config = read();
          if (!config) return;
          result.hidden = true;
          found.innerHTML = "";
          busy(event.currentTarget, t("Recherche…"), async () => {
            const calendars = await api("/api/sources/discover", { method: "POST", body: JSON.stringify(config) });
            if (!calendars.length) return report(false, t("Aucun calendrier trouvé à cette adresse."));
            found.innerHTML = pickOne("found", t("Calendriers trouvés"), calendars.map((entry) => [esc(entry.url), esc(entry.name || entry.url)]), "");
            found.querySelector("input").focus();
          });
        });
      });
      form.addEventListener("submit", (event) => {
        event.preventDefault();
        const name = String(form.elements.name.value).trim();
        if (!name) return report(false, t("Donne un nom à la source."));
        const config = read();
        if (!config) return;
        busy(form.querySelector('[type="submit"]'), t("Ajout et première synchro…"), async () => {
          if (passed !== JSON.stringify(config)) await tryOut(config);
          if (!passed) return;
          result.hidden = true;
          const added = await api("/api/sources", { method: "POST", body: JSON.stringify({ kind: chosen.kind, name, category: String(form.elements.category.value).trim() || null, ...config }) });
          dialog.close();
          toast(sourceSyncText(added.source?.name || name, added.sync));
          await refresh({ quiet: true });
        });
      });
    };

    const showProvider = (provider) => {
      grid.querySelectorAll(".provider-card").forEach((card) => card.setAttribute("aria-pressed", String(card.dataset.provider === provider.id)));
      detail.innerHTML = `<h3 class="panel-title">${esc(provider.name)}</h3>
        <div class="method-list" role="group" aria-label="${t("Méthode de connexion")}">${provider.methods.map((entry, i) => `<button type="button" class="method-pill" data-method="${i}">${esc(entry.label)}</button>`).join("")}</div>
        <div class="method-body"></div>`;
      detail.querySelectorAll(".method-pill").forEach((pill) => pill.addEventListener("click", () => showMethod(provider, Number(pill.dataset.method))));
      showMethod(provider, 0);
    };

    const showTab = (id) => {
      dialog.querySelectorAll("[data-tab]").forEach((button) => button.setAttribute("aria-selected", String(button.dataset.tab === id)));
      const providers = PROVIDERS.filter((provider) => provider.tab === id);
      grid.innerHTML = providers.map((provider) => `<button type="button" class="provider-card" data-provider="${provider.id}" aria-pressed="false"><strong>${esc(provider.name)}</strong><small>${esc(provider.hint)}</small></button>`).join("");
      grid.hidden = !providers.length;
      detail.innerHTML = providers.length ? `<p class="panel-description">${t("Choisis un service pour voir les étapes.")}</p>` : QUICK_STEPS;
    };

    dialog.querySelectorAll("[data-tab]").forEach((button) => button.addEventListener("click", () => showTab(button.dataset.tab)));
    grid.addEventListener("click", (event) => {
      const card = event.target.closest("[data-provider]");
      if (card) showProvider(PROVIDERS.find((provider) => provider.id === card.dataset.provider));
    });
    dialog.querySelector("[data-close]").addEventListener("click", () => dialog.close());
    dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.close(); });
    removeDialogOnClose(dialog);
    showTab(tab);
    dialog.showModal();
  }

  function confirmDialog({ title, message, confirmLabel }) {
    return new Promise((resolve) => {
      const dialog = document.createElement("dialog");
      dialog.className = "confirm-dialog";
      dialog.setAttribute("aria-labelledby", "confirmTitle");
      dialog.innerHTML = `<form method="dialog" class="task-form">
        <header class="task-form-head"><div><h2 id="confirmTitle">${esc(title)}</h2><p>${esc(message)}</p></div></header>
        <div class="form-actions"><button class="btn" value="cancel" autofocus>${t("Annuler")}</button><button class="btn btn-danger" value="ok">${esc(confirmLabel)}</button></div>
      </form>`;
      document.body.appendChild(dialog);
      removeDialogOnClose(dialog);
      dialog.addEventListener("close", () => resolve(dialog.returnValue === "ok"), { once: true });
      dialog.showModal();
    });
  }

  async function removeSource(id) {
    const source = (state.sources || []).find((entry) => entry.id === id);
    const name = source?.name || `#${id}`;
    const count = Number(source?.items || 0);
    const ok = await confirmDialog({
      title: t("Retirer « {0} » ?", [name]),
      message: t("Ses {0} élément{1} importé{2} (événements, fichiers et tâches liées) seront supprimés de Helvyx. La source d'origine n'est pas touchée.", [count, count === 1 ? "" : "s", count === 1 ? "" : "s"]),
      confirmLabel: t("Retirer la source"),
    });
    if (!ok) return;
    try {
      const result = await api(`/api/sources/${id}`, { method: "DELETE" });
      toast(t("{0} retirée.", [result.name || name]));
      await refresh({ quiet: true });
    } catch (failure) {
      toast(failure.message);
    }
  }

  async function toggleSource(id, input) {
    input.disabled = true;
    try {
      const source = await api(`/api/sources/${id}`, { method: "PATCH", body: JSON.stringify({ enabled: input.checked }) });
      toast(source.enabled ? t("{0} réactivée.", [source.name]) : t("{0} ne sera plus synchronisée.", [source.name]));
      await refresh({ quiet: true });
    } catch (failure) {
      input.checked = !input.checked;
      toast(failure.message);
    } finally {
      input.disabled = false;
    }
  }

