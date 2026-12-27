  // ---------- Sources (Réglages + Today empty state) ----------
  // Self-contained block: the API never returns ICS URLs, only `location`
  // (host hint for feeds, folder path for local sources).

  // A sync error in plain French (what, then what to do), the raw text collapsed as « Détail technique » (#28).
  function friendlyError(info, fallback, cls = "settings-error") {
    if (!info) return fallback ? `<span class="${cls}">${esc(fallback)}</span>` : "";
    return `<span class="${cls} friendly-error"><strong>${esc(info.message)}</strong> ${esc(info.action)}${info.detail ? `<details class="error-detail"><summary>${t("Détail technique")}</summary><code>${esc(info.detail)}</code></details>` : ""}</span>`;
  }

  function sourceSyncText(name, sync) {
    if (!sync) return t("{0} : synchronisation lancée.", [name]);
    if (sync.status === "running") return t("{0} : synchronisation en cours, Helvyx actualisera à la fin.", [name]);
    if (sync.status === "queued") return t("{0} : enregistrée, elle sera lue à la prochaine synchronisation.", [name]);
    if (sync.status === "error") return `${name} : ${sync.error_info ? `${sync.error_info.message} ${sync.error_info.action}` : t("échec — {0}", [sync.error || t("erreur inconnue")])}`;
    const parts = [];
    if (sync.new) parts.push(plural(sync.new, "nouveau", "nouveaux"));
    if (sync.updated) parts.push(t("{0} mis à jour", [sync.updated]));
    if (!parts.length) parts.push(t("rien de nouveau"));
    return `${name} : ${parts.join(", ")}.`;
  }

  // These sources have an access token in place of a link or a password.
  const usesToken = (source) => ["github", "gitlab"].includes(source.kind);

  function sourceRow(source) {
    const counts = ["ics", "caldav"].includes(source.kind)
      ? t("{0} événement{1}", [Number(source.events || 0), source.events === 1 ? "" : "s"])
      : usesToken(source) ? plural(Number(source.items || 0), "élément") : plural(Number(source.items || 0), "fichier");
    const synced = `${source.last_sync_at ? t("synchronisé {0}", [formatDate(source.last_sync_at)]) : t("pas encore synchronisé")}${source.enabled && source.next_sync_at ? t(" · prochaine {0}", [formatDate(source.next_sync_at)]) : ""}`;
    const dot = !source.enabled ? "is-off" : source.last_status === "error" ? "is-error" : source.unreadable_note || source.unsupported_repeats ? "is-warn" : "";
    return `<div class="settings-source source-admin-row${source.enabled ? "" : " is-disabled"}" data-source-id="${Number(source.id)}">
      <span class="source-dot ${dot}" aria-hidden="true"></span>
      <span class="settings-source-copy">
        <span class="settings-source-name"><span class="visually-hidden">${dot === "is-error" ? t("Erreur") : dot === "is-warn" ? t("Avertissement") : dot === "is-off" ? t("Désactivée") : "OK"} : </span>${esc(source.name)}</span>
        <span class="settings-source-detail" title="${esc(source.location || "")}">${esc(source.kind_label || source.kind)} · ${esc(String(source.location || "").split("/").filter(Boolean).pop() || source.location || "")}${source.category ? ` · ${esc(source.category)}` : ""}</span>
        <span class="settings-source-detail">${counts} · ${synced}${source.enabled ? "" : t(" · désactivée")}</span>
        ${source.last_error ? friendlyError(source.last_error_info, source.last_error) : ""}
        ${source.unreadable_note ? `<span class="settings-error is-warn">${esc(source.unreadable_note)}</span>` : ""}
        ${source.unsupported_repeats ? `<span class="settings-error is-warn">${t("Répétition lue en partie pour {0} : des dates peuvent manquer. Vérifie-les dans l’agenda d’origine.", [plural(source.unsupported_repeats, "événement")])}</span>` : ""}
        ${calendarColorPicker(source)}
      </span>
      <span class="source-admin-actions">
        <label class="switch" title="${t("Inclure dans la synchro automatique")}"><input type="checkbox" role="switch" ${source.enabled ? "checked" : ""} onchange="HelvyxUI.toggleSource(${Number(source.id)}, this)"><span>${t("Active")}</span></label>
        <button class="btn btn-small" type="button" onclick="HelvyxUI.syncOne(${Number(source.id)},this)">${t("Synchroniser")}</button>
        ${source.kind !== "local" ? `<button class="btn btn-small" type="button" data-replace-source="${Number(source.id)}">${usesToken(source) ? t("Remplacer le jeton") : t("Remplacer le lien")}</button>` : ""}
        <button class="btn btn-small btn-quiet source-remove" type="button" onclick="HelvyxUI.removeSource(${Number(source.id)})">${t("Retirer")}</button>
      </span>
    </div>`;
  }

  // New link or password for a source that keeps its items. The server reads the new address before it saves anything.
  function openReplaceSource(id) {
    const source = (state.sources || []).find((entry) => Number(entry.id) === id);
    if (!source) return;
    const account = ["caldav", "webdav"].includes(source.kind);
    const forge = usesToken(source); // the address of GitHub is fixed
    document.getElementById("replaceSource")?.remove();
    const dialog = document.createElement("dialog");
    dialog.id = "replaceSource";
    dialog.className = "replace-dialog";
    dialog.setAttribute("aria-labelledby", "replaceTitle");
    dialog.innerHTML = `<form class="task-form" novalidate>
      <header class="task-form-head"><div><h2 id="replaceTitle">${forge ? t("Remplacer le jeton de « {0} »", [esc(source.name)]) : t("Remplacer le lien de « {0} »", [esc(source.name)])}</h2>
        <p>${forge ? t("Les éléments, tâches et notes déjà importés restent. Le nouveau jeton est testé avant d’être enregistré.") : t("Les éléments, tâches et notes déjà importés restent. Le nouveau lien est testé avant d’être enregistré.")}</p></div></header>
      <p class="settings-source-detail">${t("Actuel : {0}", [esc(source.location || t("inconnu"))])}</p>
      ${forge ? `${source.kind === "gitlab" ? `<label class="form-field">${t("Nouvelle adresse (facultative)")}<input name="url" type="url" inputmode="url" autocomplete="off" spellcheck="false" placeholder="https://gitlab.com/"></label>` : ""}
      <label class="form-field">${t("Nouveau jeton d’accès")}<input name="password" type="password" autocomplete="new-password" spellcheck="false"></label>
      <p class="field-hint">${t("Copie le jeton. Helvyx lit seulement, et ne le réaffiche jamais.")}</p>` : `<label class="form-field">${account ? t("Nouvelle adresse (facultative)") : t("Nouveau lien")}<input name="url" type="${account ? "url" : "password"}" inputmode="url" autocomplete="off" spellcheck="false" placeholder="https://…"></label>
      ${account ? `<div class="form-grid"><label class="form-field">${t("Identifiant (facultatif)")}<input name="username" autocomplete="off"></label><label class="form-field">${t("Nouveau mot de passe")}<input name="password" type="password" autocomplete="new-password"></label></div>
      <p class="field-hint">${t("Un champ vide garde sa valeur. Une adresse sur un autre serveur demande aussi le mot de passe.")}</p>` : `<p class="field-hint">${t("Ce lien est secret : Helvyx ne le réaffiche jamais.")}</p>`}`}
      <p class="form-error" role="alert"></p>
      <label class="replace-confirm" hidden><input type="checkbox" name="confirm"><span>${t("C’est bien la même source : garder ses éléments")}</span></label>
      <div class="form-actions"><button class="btn" type="button" data-close>${t("Annuler")}</button><button class="btn btn-primary" type="submit">${t("Tester et remplacer")}</button></div>
    </form>`;
    document.body.appendChild(dialog);
    removeDialogOnClose(dialog);
    const form = dialog.querySelector("form");
    const error = form.querySelector(".form-error");
    const confirm = form.querySelector(".replace-confirm");
    const submit = form.querySelector('[type="submit"]');
    dialog.querySelector("[data-close]").addEventListener("click", () => dialog.close());
    // The confirmation is for the address that was tested, not for the next one.
    const first = form.elements.url || form.elements.password;
    first.addEventListener("input", () => { confirm.hidden = true; form.elements.confirm.checked = false; });
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      const value = (name) => String(form.elements[name]?.value || "");
      const body = { confirm: form.elements.confirm.checked };
      for (const name of ["url", "username"]) if (value(name).trim()) body[name] = value(name).trim();
      if (value("password")) body.password = value("password");
      if (Object.keys(body).length === 1) {
        error.textContent = forge ? t("Colle le jeton d’accès.") : account ? t("Donne la nouvelle adresse, l’identifiant ou le mot de passe.") : t("Colle le nouveau lien.");
        return first.focus();
      }
      const label = submit.textContent;
      submit.disabled = true;
      submit.textContent = t("Test en cours…");
      error.textContent = "";
      try {
        await api(`/api/sources/${id}/replace`, { method: "POST", body: JSON.stringify(body) });
        dialog.close();
        toast(forge ? t("{0} : jeton remplacé.", [source.name]) : t("{0} : lien remplacé.", [source.name]));
        await syncOne(id, document.querySelector(`[data-replace-source="${id}"]`) || submit); // it also refreshes the page
      } catch (failure) {
        error.textContent = failure.message;
        if (failure.status === 428) { confirm.hidden = false; form.elements.confirm.focus(); }
      } finally {
        submit.disabled = false;
        submit.textContent = label;
      }
    });
    dialog.showModal();
    first.focus();
  }

  document.addEventListener("click", (event) => {
    const button = event.target.closest?.("[data-replace-source]");
    if (button) openReplaceSource(Number(button.dataset.replaceSource));
  });

  // Colour of one calendar: a palette swatch, or "Auto" for the automatic hue.
  const CALENDAR_LABELS = { 185: "turquoise", 22: "orange", 42: "ambre", 285: "violet", 205: "bleu", 150: "vert" };
  function calendarColorPicker(source) {
    const id = Number(source.id);
    const current = nearestCalendarHue(source.color);
    const swatch = (hue, label, text) => `<button type="button" class="calendar-swatch${hue == null ? " is-auto" : ""}" data-color="${hue ?? "auto"}" style="--hue:${hue ?? CALENDAR_HUES[0]}" aria-pressed="${current === hue}" aria-label="${label}" title="${label}" onclick="HelvyxUI.setSourceColor(${id}, ${hue ?? "null"}, this)">${text}</button>`;
    return `<span class="calendar-colors" role="group" aria-label="${t("Couleur de l’agenda {0}", [esc(source.name)])}">${swatch(null, t("Automatique"), "Auto")}${CALENDAR_HUES.map((hue) => swatch(hue, t("Couleur {0}", [CALENDAR_LABELS[hue]]), "")).join("")}</span>`;
  }

  async function setSourceColor(id, hue, button) {
    if (button) button.disabled = true;
    try {
      await api(`/api/sources/${id}`, { method: "PATCH", body: JSON.stringify({ color: hue }) });
      await refresh({ quiet: true });
      document.querySelector(`[data-source-id="${id}"] .calendar-swatch[data-color="${hue ?? "auto"}"]`)?.focus();
    } catch (failure) {
      if (button) button.disabled = false;
      toast(failure.message);
    }
  }

  function sourcesEmptyState() {
    return `<div class="empty-state sources-empty"><strong>${t("Aucune source connectée")}</strong>
      <p>${t("Ajoute un agenda, un dossier ou un flux : Helvyx lira tes dates et tes fichiers.")}</p>
      <button class="btn btn-small empty-action" type="button" onclick="HelvyxUI.openInstallerWizard()">${icons.add}<span>${t("Ajouter une source")}</span></button></div>`;
  }

