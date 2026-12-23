  const DOCUMENT_KINDS = {
    pdf: { label: "PDF", className: "is-pdf" },
    markdown: { label: "Markdown", className: "is-markdown" },
    image: { label: "Image", className: "is-image" },
    word: { label: "Word", className: "is-word" },
    excel: { label: "Excel", className: "is-other" },
    sheet: { label: t("Tableur"), className: "is-other" },
    csv: { label: "CSV", className: "is-other" },
    other: { label: t("Fichier"), className: "is-other" },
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

  function formatBytes(size) {
    const value = Number(size) || 0;
    if (value < 1024) return `${value} o`;
    if (value < 1024 * 1024) return `${Math.round(value / 1024)} Ko`;
    return `${(value / (1024 * 1024)).toFixed(1).replace(".", ",")} Mo`;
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
    const note = view.note ? `<p class="doc-note">${esc(view.note)}</p>` : "";
    const fallback = `<div class="doc-preview-fallback">${icons.documents}<p>${t("Aperçu indisponible pour ce format. Télécharge le fichier pour le lire.")}</p>${note}</div>`;
    if (kind === "pdf") {
      body.innerHTML = `<iframe class="doc-frame" src="${fileUrl}#view=FitH" title="${t("Aperçu de {0}", [esc(doc.title)])}"></iframe>`;
    } else if (kind === "image") {
      body.innerHTML = `<button class="doc-zoom" type="button" aria-label="${t("Agrandir ou réduire l’image")}" aria-pressed="false"><img class="doc-image" src="${fileUrl}" alt="${t("Aperçu de {0}", [esc(doc.title)])}"></button>`;
      const zoom = body.querySelector(".doc-zoom");
      zoom.addEventListener("click", () => {
        const on = zoom.getAttribute("aria-pressed") !== "true";
        zoom.setAttribute("aria-pressed", String(on));
        zoom.classList.toggle("is-zoomed", on);
      });
    } else if (kind === "markdown" || kind === "docx") {
      if (!view.html && !view.note) return void (body.innerHTML = fallback);
      body.innerHTML = `${note}<div class="obsidian-doc doc-rendered">${view.html || ""}</div>`;
      if (kind === "markdown") wireDocMarkdown(body);
      if (view.truncated) body.insertAdjacentHTML("beforeend", `<p class="doc-note">${t("Document coupé : seule la première partie est affichée.")}</p>`);
    } else if (kind === "xlsx" || kind === "csv") {
      const sheets = view.sheets || [];
      if (!sheets.length) return void (body.innerHTML = fallback);
      body.innerHTML = `${note}<div class="doc-sheet-tabs"></div><div class="doc-sheet-wrap"></div>`;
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

  // Table of contents from h1–h3; [[wikilinks]] open the note or document they name.
  function wireDocMarkdown(body) {
    const rendered = body.querySelector(".doc-rendered");
    const headings = [...rendered.querySelectorAll("h1, h2, h3")];
    if (headings.length > 1) {
      const nav = document.createElement("nav");
      nav.className = "doc-toc";
      nav.setAttribute("aria-label", t("Sommaire du document"));
      headings.forEach((heading, index) => {
        heading.id = `doc-h-${index}`;
        const link = document.createElement("a");
        link.href = `#doc-h-${index}`;
        link.className = `doc-toc-${heading.tagName.toLowerCase()}`;
        link.textContent = heading.textContent;
        nav.appendChild(link);
      });
      rendered.before(nav);
    }
  }

