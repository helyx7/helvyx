  // Getters: the label follows the language, whenever it is read.
  const DOCUMENT_KINDS = {
    pdf: { label: "PDF" },
    markdown: { label: "Markdown" },
    image: { label: "Image" },
    word: { label: "Word" },
    excel: { label: "Excel" },
    sheet: { get label() { return t("Tableur"); } },
    csv: { label: "CSV" },
    other: { get label() { return t("Fichier"); } },
  };

  function documentKind(doc) {
    const mime = String(doc.mime || "").toLowerCase();
    const name = String(doc.title || "").toLowerCase();
    if (mime.includes("pdf") || name.endsWith(".pdf")) return "pdf";
    if (mime.includes("markdown") || name.endsWith(".md")) return "markdown";
    if (mime.startsWith("image/") || /\.(png|jpe?g|gif|webp|svg)$/.test(name)) return "image";
    if (mime.includes("word") || name.endsWith(".docx")) return "word";
    if (/\.(xls|xlsb|ods)$/.test(name) || mime.includes("opendocument.spreadsheet") || mime.includes("ms-excel")) return "sheet";
    if (mime.includes("spreadsheet") || /\.(xlsx|xlsm)$/.test(name)) return "excel";
    if (mime.includes("csv") || /\.(csv|tsv)$/.test(name)) return "csv";
    return "other";
  }

  // « ZIP » or « SH » says more than « Fichier ».
  function docKindLabel(doc) {
    const kind = documentKind(doc);
    return (kind === "other" && FILE_ENDING.exec(doc.title)?.[1].toUpperCase()) || DOCUMENT_KINDS[kind].label;
  }

  function formatBytes(size) {
    const value = Number(size) || 0;
    const [byte, kilo, mega] = lang() === "en" ? ["B", "KB", "MB"] : ["o", "Ko", "Mo"];
    if (value < 1024) return `${value} ${byte}`;
    if (value < 1024 * 1024) return `${Math.round(value / 1024)} ${kilo}`;
    const text = (value / (1024 * 1024)).toFixed(1);
    return `${lang() === "en" ? text : text.replace(".", ",")} ${mega}`;
  }

  // Extensions the type label already says. Any other ending stays: « v2.final » is part of the name.
  const FILE_ENDING = /\.(pdf|md|markdown|txt|docx?|odt|rtf|xls[xmb]?|ods|csv|tsv|pptx?|odp|png|jpe?g|gif|webp|svg|heic|zip|7z|rar|tar|t?gz|html?|xml|json|ya?ml|toml|sh|py|js|ts|css|rs|java|sql|log|epub|ics|eml|mp[34])$/i;

  // The name of a file as a title. Only the page uses it: the exact name stays in tooltips, under the title and in downloads.
  function docTitle(name) {
    const raw = String(name || "");
    let title = raw.split(/[\\/]/).filter(Boolean).pop() || raw;
    try { title = decodeURIComponent(title); } catch { /* a real % */ }
    if (/[ÃÂ]/.test(title) && !/[^\x00-\xff]/.test(title)) { // « RÃ©sumÃ© »: UTF-8 that was read as Latin-1
      try { title = new TextDecoder("utf-8", { fatal: true }).decode(Uint8Array.from(title, (c) => c.charCodeAt(0))); } catch { /* a real Ã */ }
    }
    title = title.normalize("NFC").replace(FILE_ENDING, "");
    // « fiche.chap.4 » uses dots as spaces, « v2.1 » does not.
    if (!/\s/.test(title) && (title.match(/\./g) || []).length > 1) title = title.replace(/(?<!\d)\.|\.(?!\d)/g, " ");
    title = title.replace(/[_\s\x00-\x1f]+/g, " ").trim();
    if (!title) return raw;
    return /^\p{Ll}(?!\p{Lu})/u.test(title) ? title[0].toLocaleUpperCase("fr") + title.slice(1) : title;
  }

  function docSheet(sheet) {
    const table = document.createElement("table");
    table.className = "doc-table";
    sheet.rows.forEach((row, index) => {
      const tr = document.createElement("tr");
      row.forEach((cell) => {
        const el = document.createElement(index === 0 ? "th" : "td");
        el.textContent = cell;
        tr.appendChild(el);
      });
      table.appendChild(tr);
    });
    return table;
  }

  function renderDocBody(body, doc, view, fileUrl) {
    const kind = view.kind;
    const empty = `<p class="panel-description">${t("Ce fichier est vide.")}</p>`;
    if (Number(doc.size) === 0) return void (body.innerHTML = empty);
    const note = view.note ? `<p class="doc-note">${esc(view.note)}</p>` : "";
    const fallback = `<div class="doc-preview-fallback">${icons.documents}<p>${t("Aperçu indisponible pour ce format. Télécharge le fichier pour le lire.")}</p>${note}</div>`;
    if (kind === "pdf") {
      body.innerHTML = `<iframe class="doc-frame" src="${fileUrl}#view=FitH" title="${t("Aperçu de {0}", [esc(docTitle(doc.title))])}"></iframe><p class="panel-description">${t("Le PDF ne s’affiche pas ?")} <a href="${fileUrl}" target="_blank" rel="noopener noreferrer">${t("Ouvrir le fichier")}</a></p>`;
    } else if (kind === "image") {
      // The button is not the area that scrolls: a scrolling button traps the keyboard in Firefox.
      body.innerHTML = `<div class="doc-zoom"><img class="doc-image" src="${fileUrl}" alt="${t("Aperçu de {0}", [esc(docTitle(doc.title))])}"></div>`;
      const zoom = body.firstElementChild;
      const button = document.createElement("button");
      button.type = "button";
      button.className = "btn btn-small doc-zoom-toggle";
      button.textContent = t("Agrandir l’image");
      body.closest(".knowledge-doc").querySelector(".doc-viewer-actions > .btn-quiet").before(button);
      const toggle = () => { button.textContent = zoom.classList.toggle("is-zoomed") ? t("Réduire l’image") : t("Agrandir l’image"); };
      button.addEventListener("click", toggle);
      zoom.addEventListener("click", toggle);
    } else if (kind === "markdown" || kind === "docx") {
      if (!view.html?.trim() && !view.note) return void (body.innerHTML = empty);
      body.innerHTML = `${note}<div class="obsidian-doc doc-rendered">${view.html || ""}</div>`;
      if (kind === "markdown") wireDocMarkdown(body);
      if (view.truncated) body.insertAdjacentHTML("beforeend", `<p class="doc-note">${t("Document coupé : seule la première partie est affichée.")}</p>`);
    } else if (kind === "xlsx" || kind === "csv") {
      const sheets = view.sheets || [];
      if (!sheets.length) return void (body.innerHTML = fallback);
      body.innerHTML = `${note}<div class="doc-sheet-tabs" role="group" aria-label="${t("Feuilles")}"></div><div class="doc-sheet-wrap"></div>`;
      const tabs = body.querySelector(".doc-sheet-tabs");
      const wrap = body.querySelector(".doc-sheet-wrap");
      const show = (index) => {
        const sheet = sheets[index];
        wrap.replaceChildren(docSheet(sheet));
        if (sheet.truncated) {
          const info = document.createElement("p");
          info.className = "doc-note";
          info.textContent = t("Affichage limité à {0} lignes. Télécharge le fichier pour tout voir.", [sheet.rows.length]);
          wrap.appendChild(info);
        }
        tabs.querySelectorAll("button").forEach((button, i) => button.setAttribute("aria-pressed", String(i === index)));
      };
      sheets.forEach((sheet, index) => {
        const button = document.createElement("button");
        button.type = "button";
        button.className = "doc-sheet-tab";
        button.textContent = sheet.name;
        button.addEventListener("click", () => show(index));
        tabs.appendChild(button);
      });
      if (sheets.length < 2) tabs.remove();
      show(0);
    } else if (kind === "text") {
      // `html` is the server-sanitized, colored copy (known languages); `text` is the plain fallback.
      if (view.html) {
        body.innerHTML = `${note}<div class="doc-code doc-code-colored">${view.html}</div>`;
      } else {
        body.innerHTML = `${note}<pre class="doc-code"></pre>`;
        body.querySelector(".doc-code").textContent = view.text || "";
      }
      if (view.truncated) body.insertAdjacentHTML("beforeend", `<p class="doc-note">${t("Fichier coupé : seule la première partie est affichée.")}</p>`);
    } else {
      body.innerHTML = fallback;
    }
  }

  // [[name]] in a note or a document: the server resolves it (note first, then document, file name without extension,
  // case-insensitive) and the workspace opens it. Unknown names get a short message.
  async function openWikilink(name) {
    const { match } = await api(`/api/links/resolve?name=${encodeURIComponent(name)}`);
    if (!match) return toast(t("Pas de note ni de document « {0} ».", [name]));
    openKnowledge(match.kind === "note" ? "note" : "doc", match.id);
  }

  // Opens one note or document in the unified workspace, with filters cleared so it is in the list.
  function openKnowledge(type, id) {
    notesUI.active = type === "note" ? id : null;
    notesUI.doc = type === "doc" ? id : null;
    notesUI.q = "";
    notesUI.tag = "";
    notesUI.category = "";
    notesUI.tab = "preview";
    navigate(type === "note" ? "notes" : "documents");
  }
  const openDocument = (id) => openKnowledge("doc", Number(id));

  // What stands before the text of a document. On the phone it is one line that opens on tap, so that the text comes first;
  // from the tablet up it is always open and its line is not shown.
  const docFold = (label, html) => `<details class="fold doc-fold" ${PHONE.matches ? "" : "open"}><summary>${label}</summary>${html}</details>`;
  PHONE.addEventListener("change", () => { if (!PHONE.matches) document.querySelectorAll(".doc-fold").forEach((fold) => { fold.open = true; }); });

  // Table of contents from h1–h3; [[wikilinks]] open the note or document they name.
  function wireDocMarkdown(body) {
    const rendered = body.querySelector(".doc-rendered");
    const headings = [...rendered.querySelectorAll("h1, h2, h3")];
    const properties = rendered.querySelector(":scope > .properties");
    if (properties) properties.outerHTML = docFold(t("Propriétés"), properties.outerHTML);
    if (headings.length > 1) {
      const nav = document.createElement("nav");
      nav.className = "doc-toc";
      nav.setAttribute("aria-label", t("Sommaire du document"));
      nav.innerHTML = docFold(t("Sommaire"), '<div class="doc-toc-links"></div>');
      const links = nav.querySelector(".doc-toc-links");
      headings.forEach((heading, index) => {
        heading.id = `doc-h-${index}`;
        const link = document.createElement("a");
        link.href = `#doc-h-${index}`;
        link.className = `doc-toc-${heading.tagName.toLowerCase()}`;
        link.textContent = heading.textContent;
        links.appendChild(link);
      });
      rendered.before(nav);
    }
  }

