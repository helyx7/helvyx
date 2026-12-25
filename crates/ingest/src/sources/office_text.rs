//! Plain text of Word files and spreadsheets, for the search.
//!
//! The files are untrusted: sizes are bounded, and an unreadable one gives no text instead of an error.
//! The old .xls format is not read: calamine allocates its whole grid (up to 100 million cells) while
//! it opens the file, before any limit can apply. Such a file is imported without text, with a warning.

use anyhow::{Context, Result, bail, ensure};
use calamine::{Data, Reader, Xlsx, XlsxError};
use quick_xml::events::{BytesStart, Event};
use std::io::{Cursor, Read};
use std::path::Path;

const MAX_ZIP_UNCOMPRESSED: u64 = 50 * 1024 * 1024;
/// Compressed size of a spreadsheet, as in the preview of the server.
const MAX_SHEET_BYTES: usize = 15 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 5_000;
const MAX_DOCX_BLOCKS: usize = 5_000;
const MAX_SHEETS: usize = 8;
const MAX_SHEET_CELLS: usize = 50_000;
/// Same cap as the text files of [`super::local`].
const MAX_CHARS: usize = 200_000;

type Zip<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;
type ReadText = fn(&[u8]) -> Result<String>;

/// How to read this type of file, `None` when it is not a Word file or a spreadsheet.
fn reader(path: &Path, mime: &str) -> Option<ReadText> {
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "docx" | "docm" | "dotx" | "dotm" => Some(docx_text),
        "xlsx" | "xlsm" | "xltx" | "xltm" => Some(xlsx_text),
        "ods" => Some(ods_text),
        "xls" => Some(xls_text),
        _ if mime.contains("wordprocessingml") => Some(docx_text),
        _ if mime.contains("spreadsheetml") => Some(xlsx_text),
        _ if mime == "application/vnd.oasis.opendocument.spreadsheet" => Some(ods_text),
        _ if mime == "application/vnd.ms-excel" => Some(xls_text),
        _ => None,
    }
}

/// Whether [`extract`] knows this type of file.
pub fn handles(path: &Path, mime: &str) -> bool {
    reader(path, mime).is_some()
}

/// Text of a .docx, .xlsx or .ods file. `None` for any other type, for a file without text, and for an
/// .xls, corrupt, encrypted or too large one (logged).
pub fn extract(path: &Path, mime: &str, bytes: &[u8]) -> Option<String> {
    let read = reader(path, mime)?;
    match check_zip_budget(bytes).and_then(|()| read(bytes)) {
        Ok(text) => Some(text).filter(|t| !t.is_empty()),
        Err(e) => {
            tracing::warn!("no text read from {}: {e:#}", path.display());
            None
        }
    }
}

/// Reads only the sizes declared in the zip directory: no entry is inflated. A file that is not a zip
/// passes, its own parser decides.
fn check_zip_budget(bytes: &[u8]) -> Result<()> {
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return Ok(());
    };
    ensure!(archive.len() <= MAX_ZIP_ENTRIES, "too many zip entries");
    let mut total: u64 = 0;
    for index in 0..archive.len() {
        total = total.saturating_add(archive.by_index_raw(index)?.size());
        ensure!(total <= MAX_ZIP_UNCOMPRESSED, "too large once unzipped");
    }
    Ok(())
}

/// Inflates every entry into nothing, to know its real size: the declared one can lie, and calamine
/// reads the entries without a limit.
fn check_inflated_size(bytes: &[u8], budget: u64) -> Result<()> {
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        return Ok(());
    };
    let mut remaining = budget;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?.take(remaining + 1);
        let size = std::io::copy(&mut entry, &mut std::io::sink())?;
        ensure!(size <= remaining, "too large once unzipped");
        remaining -= size;
    }
    Ok(())
}

/// Inflates one part. `remaining` is shared by all the parts of a file and counts the bytes really
/// inflated: the declared sizes can lie.
fn read_part(archive: &mut Zip, name: &str, remaining: &mut u64) -> Result<String> {
    let mut xml = Vec::new();
    let read = archive
        .by_name(name)?
        .take(*remaining + 1)
        .read_to_end(&mut xml);
    // Before the read error: a failed read has inflated bytes too.
    let left = remaining.checked_sub(xml.len() as u64);
    *remaining = left.unwrap_or(0);
    ensure!(left.is_some(), TooLarge);
    read?;
    Ok(String::from_utf8_lossy(&xml).into_owned())
}

/// The unzip budget is spent: the whole file is refused.
#[derive(Debug, thiserror::Error)]
#[error("too large once unzipped")]
struct TooLarge;

/// Text being collected: no NUL (PostgreSQL refuses it), single spaces, no empty line, at most
/// [`MAX_CHARS`] characters.
#[derive(Default)]
struct Text {
    out: String,
    chars: usize,
    /// Space or line break seen since the last word, written only if another word follows.
    gap: Option<char>,
    /// Bytes received, padding included.
    seen: u64,
}

impl Text {
    fn push(&mut self, raw: &str) {
        self.seen += raw.len() as u64;
        for c in raw.chars().filter(|c| *c != '\0') {
            if c.is_whitespace() {
                let line = c == '\n' || self.gap == Some('\n');
                self.gap = Some(if line { '\n' } else { ' ' });
                continue;
            }
            let gap = self.gap.take().filter(|_| !self.out.is_empty());
            if self.chars + 1 + gap.iter().len() > MAX_CHARS {
                self.chars = MAX_CHARS;
                return;
            }
            for c in gap.into_iter().chain([c]) {
                self.out.push(c);
                self.chars += 1;
            }
        }
    }

    /// Padding does not count as text. It only stops the reading past the size of a whole file, which
    /// takes one long shared string repeated by many cells.
    fn is_full(&self) -> bool {
        self.chars >= MAX_CHARS || self.seen > MAX_ZIP_UNCOMPRESSED
    }

    /// Add an XML event that stands for characters.
    fn push_event(&mut self, event: Event) {
        match event {
            Event::Text(t) => self.push(&t.into_inner()),
            Event::CData(t) => self.push(&t.into_inner()),
            Event::GeneralRef(r) => match r.resolve_char_ref() {
                Ok(Some(c)) => self.push(c.encode_utf8(&mut [0; 4])),
                Ok(None) => self
                    .push(quick_xml::escape::resolve_xml_entity(&r.xml10_content()).unwrap_or(" ")),
                Err(_) => self.push(" "), // not a character, such as &#0;
            },
            _ => {}
        }
    }
}

fn docx_text(bytes: &[u8]) -> Result<String> {
    docx_text_within(bytes, MAX_ZIP_UNCOMPRESSED)
}

fn docx_text_within(bytes: &[u8], mut remaining: u64) -> Result<String> {
    let mut archive = Zip::new(Cursor::new(bytes))?;
    let mut margins: Vec<String> = archive
        .file_names()
        .flatten()
        .filter(|n| {
            (n.starts_with("word/header") || n.starts_with("word/footer")) && n.ends_with(".xml")
        })
        .map(|n| n.into_owned())
        .collect();
    margins.sort();
    // The zip crate drops a repeated name; two spellings of one name could still open the same entry.
    margins.dedup();
    let mut text = Text::default();
    let mut blocks = 0;
    let body = "word/document.xml";
    for name in std::iter::once(body).chain(margins.iter().map(String::as_str)) {
        if blocks >= MAX_DOCX_BLOCKS || text.is_full() {
            break;
        }
        let part = read_part(&mut archive, name, &mut remaining)
            .and_then(|xml| word_text(&xml, &mut blocks));
        match part {
            Ok(part) => {
                text.push("\n");
                text.push(&part);
            }
            Err(e) if name == body || e.is::<TooLarge>() => {
                return Err(e).context(name.to_string());
            }
            // Nothing of a broken part is kept.
            Err(e) => tracing::warn!("header or footer {name} not read: {e:#}"),
        }
    }
    Ok(text.out)
}

/// The text runs of one Word part, one line per paragraph (a table cell holds paragraphs too).
fn word_text(xml: &str, blocks: &mut usize) -> Result<String> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut text = Text::default();
    let mut in_text = false;
    while *blocks < MAX_DOCX_BLOCKS && !text.is_full() {
        match reader.read_event()? {
            Event::Eof => break,
            Event::Start(e) if e.local_name().as_ref() == "t" => in_text = true,
            Event::Start(e) | Event::Empty(e) => {
                if matches!(e.local_name().as_ref(), "tab" | "br" | "cr") {
                    text.push(" ");
                }
            }
            Event::End(e) => match e.local_name().as_ref() {
                "t" => in_text = false,
                "p" => {
                    text.push("\n");
                    *blocks += 1;
                }
                _ => {}
            },
            event if in_text => text.push_event(event),
            _ => {}
        }
    }
    Ok(text.out)
}

fn xls_text(_: &[u8]) -> Result<String> {
    bail!("the old .xls format is not read, save the file as .xlsx");
}

/// The limits come before calamine: the release build aborts on a panic and nothing catches a lack of
/// memory, so a file it cannot take would stop the server.
fn xlsx_text(bytes: &[u8]) -> Result<String> {
    ensure!(bytes.len() <= MAX_SHEET_BYTES, "spreadsheet too large");
    check_inflated_size(bytes, MAX_ZIP_UNCOMPRESSED)?;
    // Not `open_workbook_auto_from_rs`: it tries .xls first, whatever the name of the file.
    let mut book = Xlsx::new(Cursor::new(bytes))?;
    let mut text = Text::default();
    let mut count = 0;
    for name in book.sheet_names().into_iter().take(MAX_SHEETS) {
        if count >= MAX_SHEET_CELLS || text.is_full() {
            break;
        }
        // Cell by cell: two cells far apart would make `worksheet_range` allocate the whole rectangle
        // between them.
        let mut cells = match book.worksheet_cells_reader(&name) {
            Err(XlsxError::NotAWorksheet(_)) => continue, // a chart
            cells => cells?,
        };
        let mut row = None;
        while count < MAX_SHEET_CELLS
            && !text.is_full()
            && let Some(cell) = cells.next_cell()?
        {
            let value = Data::from(cell.get_value().clone());
            if value == Data::Empty {
                continue;
            }
            let this_row = Some(cell.get_position().0);
            text.push(if row == this_row { " " } else { "\n" });
            row = this_row;
            text.push(&value.to_string());
            count += 1;
        }
    }
    Ok(text.out)
}

fn ods_text(bytes: &[u8]) -> Result<String> {
    ensure!(bytes.len() <= MAX_SHEET_BYTES, "spreadsheet too large");
    let mut archive = Zip::new(Cursor::new(bytes))?;
    let mut remaining = MAX_ZIP_UNCOMPRESSED;
    ods_cells(&read_part(&mut archive, "content.xml", &mut remaining)?)
}

/// The cells of an OpenDocument `content.xml`, one line per row, read as they come: calamine would
/// build the whole grid. A repeated cell or row is written once, its words are the same.
fn ods_cells(xml: &str) -> Result<String> {
    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().expand_empty_elements = true;
    let mut text = Text::default();
    let (mut sheets, mut count) = (0, 0);
    let mut in_table = false;
    // Depths: a comment has its own paragraphs and can be inside one.
    let (mut paragraph_depth, mut comment_depth) = (0usize, 0usize);
    // The open cell: length of the text before it, and its value if it shows no text.
    let mut cell: Option<(usize, Option<String>)> = None;
    while count < MAX_SHEET_CELLS && !text.is_full() {
        match reader.read_event()? {
            Event::Eof => break,
            Event::Start(e) => match e.name().as_ref() {
                "table:table" => {
                    if sheets == MAX_SHEETS {
                        break;
                    }
                    sheets += 1;
                    in_table = true;
                }
                // Outside a table, a cell is the old value of a tracked change.
                "table:table-cell" | "table:covered-table-cell" if in_table => {
                    cell = Some((text.out.len(), cell_value(&e)));
                }
                "office:annotation" => comment_depth += 1,
                "text:p" => paragraph_depth += 1,
                "text:s" | "text:tab" | "text:line-break"
                    if paragraph_depth > 0 && comment_depth == 0 =>
                {
                    text.push(" ")
                }
                _ => {}
            },
            Event::End(e) => match e.name().as_ref() {
                "table:table" => in_table = false,
                "table:table-row" => text.push("\n"),
                "table:table-cell" | "table:covered-table-cell" => {
                    let Some((before, value)) = cell.take() else {
                        continue;
                    };
                    if text.out.len() == before
                        && let Some(value) = value
                    {
                        text.push(&value);
                    }
                    count += usize::from(text.out.len() > before);
                    text.push(" ");
                }
                "office:annotation" => comment_depth -= 1,
                "text:p" => {
                    paragraph_depth -= 1;
                    if comment_depth == 0 {
                        text.push(" ");
                    }
                }
                _ => {}
            },
            event if cell.is_some() && paragraph_depth > 0 && comment_depth == 0 => {
                text.push_event(event)
            }
            _ => {}
        }
    }
    // An encrypted file has a content.xml that is not XML.
    ensure!(sheets > 0, "no sheet in content.xml");
    Ok(text.out)
}

/// Value written in the attributes of an OpenDocument cell.
fn cell_value(cell: &BytesStart) -> Option<String> {
    let value = cell.attributes().flatten().find(|a| {
        matches!(
            a.key.as_ref(),
            "office:string-value"
                | "office:value"
                | "office:date-value"
                | "office:time-value"
                | "office:boolean-value"
        )
    })?;
    let value = quick_xml::escape::unescape(&value.value).ok()?;
    Some(value.into_owned())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::io::Write;

    const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
    const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
    const ODS: &str = "application/vnd.oasis.opendocument.spreadsheet";

    pub fn zip_of(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, body) in parts {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn docx(bytes: &[u8]) -> Option<String> {
        extract(Path::new("a.docx"), DOCX, bytes)
    }

    /// A workbook with one sheet per item, `None` for a sheet whose file is missing.
    fn workbook(sheets: &[Option<&str>]) -> Vec<u8> {
        let (mut list, mut links) = (String::new(), String::new());
        let mut files = Vec::new();
        for (i, data) in sheets.iter().enumerate() {
            list += &format!(r#"<sheet name="S{i}" sheetId="{}" r:id="r{i}"/>"#, i + 1);
            links += &format!(
                r#"<Relationship Id="r{i}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{i}.xml"/>"#
            );
            if let Some(data) = data {
                files.push((
                    format!("xl/worksheets/sheet{i}.xml"),
                    format!(
                        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{data}</sheetData></worksheet>"#
                    ),
                ));
            }
        }
        let list = format!(
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>{list}</sheets></workbook>"#
        );
        let links = format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{links}</Relationships>"#
        );
        let mut parts = vec![
            (
                "_rels/.rels",
                r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
            ),
            ("xl/workbook.xml", &list),
            ("xl/_rels/workbook.xml.rels", &links),
        ];
        parts.extend(files.iter().map(|(n, b)| (n.as_str(), b.as_str())));
        zip_of(&parts)
    }

    fn xlsx(sheet_data: &str) -> Vec<u8> {
        workbook(&[Some(sheet_data)])
    }

    #[test]
    fn at_most_eight_sheets_and_none_after_the_cell_limit() {
        let read = |bytes: &[u8]| extract(Path::new("a.xlsx"), XLSX, bytes);
        let rows: Vec<String> = (0..MAX_SHEETS + 1)
            .map(|i| format!("<row><c><v>{i}</v></c></row>"))
            .collect();
        let sheets: Vec<_> = rows.iter().map(|r| Some(r.as_str())).collect();
        assert_eq!(
            read(&workbook(&sheets)).as_deref(),
            Some("0\n1\n2\n3\n4\n5\n6\n7")
        );

        // Opening the missing sheet is an error, so it shows whether the reading went on.
        assert_eq!(read(&workbook(&[Some(&rows[1]), None])), None);
        let full =
            format!("<row>{}</row>", "<c><v>1</v></c>".repeat(100)).repeat(MAX_SHEET_CELLS / 100);
        let text = read(&workbook(&[Some(&full), None])).unwrap();
        assert_eq!(text.split_whitespace().count(), MAX_SHEET_CELLS);
    }

    #[test]
    fn a_broken_footer_keeps_the_body() {
        let body = ("word/document.xml", "<w:p><w:t>Corps</w:t></w:p>");
        let bytes = zip_of(&[
            body,
            ("word/footer1.xml", "<w:p><w:t>Perdu</w:t></w:p><a></b>"),
            ("word/header1.xml", "<w:p><w:t>Haut</w:t></w:p>"),
        ]);
        assert_eq!(docx(&bytes).as_deref(), Some("Corps\nHaut"));
    }

    #[test]
    fn the_bytes_really_inflated_are_counted_over_all_the_parts() {
        let part = |word: &str| format!("<w:p><w:t>{word}</w:t></w:p>");
        let (a, b, c) = (part("un"), part("de"), part("tr"));
        let bytes = zip_of(&[
            ("word/document.xml", &a),
            ("word/footer1.xml", &b),
            ("word/footer2.xml", &c),
        ]);
        let size = a.len() as u64;
        assert_eq!(docx_text_within(&bytes, 3 * size).unwrap(), "un\nde\ntr");
        // Each part fits alone, not the three together. No cut text: the file is refused.
        for budget in [3 * size - 1, 2 * size, size - 1, 0] {
            let e = docx_text_within(&bytes, budget).unwrap_err();
            assert!(e.is::<TooLarge>(), "{budget}: {e:#}");
        }
        assert!(check_inflated_size(&bytes, 3 * size).is_ok());
        assert!(check_inflated_size(&bytes, 3 * size - 1).is_err());
    }

    #[test]
    fn a_zip_that_lies_about_its_sizes_is_refused_for_spreadsheets() {
        let zeros = "\0".repeat(MAX_ZIP_UNCOMPRESSED as usize + 1);
        let mut bytes = zip_of(&[("xl/sharedStrings.xml", &zeros)]);
        let real = (zeros.len() as u32).to_le_bytes();
        let at: Vec<usize> = (0..bytes.len() - 3)
            .filter(|&i| bytes[i..i + 4] == real)
            .collect();
        assert!(!at.is_empty());
        for i in at {
            bytes[i..i + 4].copy_from_slice(&10u32.to_le_bytes());
        }
        assert!(check_zip_budget(&bytes).is_ok(), "the declared size passes");
        assert!(check_inflated_size(&bytes, MAX_ZIP_UNCOMPRESSED).is_err());
        assert_eq!(extract(Path::new("a.xlsx"), XLSX, &bytes), None);
    }

    #[test]
    fn a_spreadsheet_over_the_input_limit_is_refused() {
        for read in [xlsx_text, ods_text] {
            let e = read(&vec![0; MAX_SHEET_BYTES + 1]).unwrap_err();
            assert_eq!(e.to_string(), "spreadsheet too large");
        }
        assert!(!handles(
            Path::new("a.xlsb"),
            "application/vnd.ms-excel.sheet.binary.macroEnabled.12"
        ));
        assert!(!handles(Path::new("a.pdf"), "application/pdf"));
    }

    #[test]
    fn cdata_is_text_and_a_bad_character_reference_is_skipped() {
        let xml = "<w:p><w:t><![CDATA[a < b]]></w:t><w:t>c&#0;d&#x110000;e</w:t></w:p>";
        let bytes = zip_of(&[("word/document.xml", xml)]);
        assert_eq!(docx(&bytes).as_deref(), Some("a < bc d e"));
    }

    #[test]
    fn word_gives_its_text_without_markup() {
        let body = r#"<?xml version="1.0"?><w:document xmlns:w="x"><w:body>
          <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Chapitre &amp; caf&#233;</w:t></w:r></w:p>
          <w:p><w:r><w:t>Pho</w:t></w:r><w:r><w:t xml:space="preserve">tosynthèse   en</w:t><w:tab/><w:t>bref</w:t></w:r></w:p>
          <w:p/><w:p></w:p>
          <w:tbl><w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
          <w:p><w:r><w:instrText>PAGE</w:instrText><w:t>nul&#0;</w:t></w:r></w:p>
        </w:body></w:document>"#;
        // XML has no NUL reference; a raw one is what a broken writer leaves.
        let body = body.replace("&#0;", "\0");
        let bytes = zip_of(&[
            (
                "word/footer1.xml",
                "<w:ftr><w:p><w:r><w:t>Pied</w:t></w:r></w:p></w:ftr>",
            ),
            ("word/document.xml", &body),
        ]);
        let expected = "Chapitre & café\nPhotosynthèse en bref\nA\nB\nnul\nPied";
        assert_eq!(docx(&bytes).as_deref(), Some(expected));
        assert_eq!(
            extract(Path::new("sans-extension"), DOCX, &bytes).as_deref(),
            Some(expected)
        );
    }

    #[test]
    fn spreadsheets_give_their_cells() {
        // The last cell is at the far corner of the sheet.
        let bytes = xlsx(
            r#"<row r="1"><c r="A1" t="inlineStr"><is><t>Nom</t></is></c><c r="B1"><v>12.5</v></c></row>
               <row r="1048576"><c r="XFD1048576" t="inlineStr"><is><t>Loin</t></is></c></row>"#,
        );
        let text = extract(Path::new("a.xlsx"), XLSX, &bytes);
        assert_eq!(text.as_deref(), Some("Nom 12.5\nLoin"));

        let text = extract(
            Path::new("a.ods"),
            ODS,
            &ods(
                r#"<table:table table:name="F"><table:table-row><table:table-cell office:value-type="string"><text:p>Lune<text:s text:c="2"/>&amp; <text:span>mer</text:span></text:p><text:p>bis</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="3.5"><text:p>3,50</text:p></table:table-cell><table:table-cell office:value-type="float" office:value="7"/></table:table-row></table:table>"#,
            ),
        );
        assert_eq!(text.as_deref(), Some("Lune & mer bis 3,50 7"));
    }

    fn ods(tables: &str) -> Vec<u8> {
        let content = format!(
            r#"<office:document-content xmlns:office="o" xmlns:table="t" xmlns:text="x"><office:body><office:spreadsheet>{tables}</office:spreadsheet></office:body></office:document-content>"#
        );
        zip_of(&[("mimetype", ODS), ("content.xml", &content)])
    }

    #[test]
    fn repeated_and_far_ods_cells_cost_nothing() {
        let read = |tables: &str| extract(Path::new("a.ods"), ODS, &ods(tables));
        // Built as a grid, each sheet would hold 17 billion cells.
        let text = read(
            r#"<table:table><table:table-row><table:table-cell><text:p>Coin</text:p></table:table-cell></table:table-row>
               <table:table-row table:number-rows-repeated="1048574"><table:table-cell table:number-columns-repeated="16384"/></table:table-row>
               <table:table-row><table:table-cell table:number-columns-repeated="16383"/><table:table-cell><text:p>Loin</text:p></table:table-cell></table:table-row></table:table>
               <table:table><table:table-row table:number-rows-repeated="1048576"><table:table-cell table:number-columns-repeated="16384"><text:p>Encore</text:p></table:table-cell></table:table-row></table:table>"#,
        );
        assert_eq!(text.as_deref(), Some("Coin\nLoin\nEncore"));
    }

    #[test]
    fn ods_limits_comments_and_encrypted_content() {
        let read = |tables: &str| extract(Path::new("a.ods"), ODS, &ods(tables));
        let cell = "<table:table-cell><text:p>1</text:p></table:table-cell>";
        let table = |cells: &str| {
            format!("<table:table><table:table-row>{cells}</table:table-row></table:table>")
        };
        let words = |text: Option<String>| text.unwrap().split_whitespace().count();
        assert_eq!(words(read(&table(cell).repeat(MAX_SHEETS + 1))), MAX_SHEETS);
        assert_eq!(
            words(read(&table(&cell.repeat(MAX_SHEET_CELLS + 5)))),
            MAX_SHEET_CELLS
        );

        let hidden = format!(
            "<table:tracked-changes>{cell}</table:tracked-changes>{}",
            table(
                "<table:table-cell><office:annotation><text:p>note</text:p></office:annotation><text:p>vu</text:p></table:table-cell>"
            )
        );
        assert_eq!(read(&hidden).as_deref(), Some("vu"));

        let encrypted = zip_of(&[("content.xml", "\u{1}\u{2}chiffré")]);
        assert_eq!(extract(Path::new("a.ods"), ODS, &encrypted), None);
        assert!(ods_text(&encrypted).is_err());
    }

    #[test]
    fn a_comment_inside_an_ods_paragraph_keeps_the_text_around_it() {
        let bytes = ods(
            "<table:table><table:table-row><table:table-cell><text:p>avant<office:annotation><text:p>note<text:tab/></text:p><text:p>suite</text:p></office:annotation>-après<text:tab/>fin</text:p></table:table-cell></table:table-row></table:table>",
        );
        let text = extract(Path::new("a.ods"), ODS, &bytes);
        assert_eq!(text.as_deref(), Some("avant-après fin"));
    }

    #[test]
    fn two_headers_with_the_same_name_are_read_once() {
        let body = "<w:p><w:t>Corps</w:t></w:p>";
        let header = "<w:p><w:t>Haut</w:t></w:p>";
        let mut bytes = zip_of(&[
            ("word/document.xml", body),
            ("word/header1.xml", header),
            ("word/header2.xml", header),
        ]);
        // The zip writer refuses a name used twice.
        let name = b"word/header2.xml";
        let at: Vec<usize> = (0..=bytes.len() - name.len())
            .filter(|&i| bytes[i..].starts_with(name))
            .collect();
        assert_eq!(at.len(), 2, "local header and directory");
        for i in at {
            bytes[i..i + name.len()].copy_from_slice(b"word/header1.xml");
        }
        let budget = (body.len() + header.len()) as u64;
        assert_eq!(docx_text_within(&bytes, budget).unwrap(), "Corps\nHaut");
    }

    #[test]
    fn shared_strings_are_read_and_a_wrong_index_gives_nothing() {
        let read = |index: &str| {
            let sheet = format!(r#"<row r="1"><c r="A1" t="s"><v>{index}</v></c></row>"#);
            let mut zip = zip::ZipWriter::new_append(Cursor::new(xlsx(&sheet))).unwrap();
            zip.start_file(
                "xl/sharedStrings.xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(br#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" uniqueCount="2"><si><t>Un</t></si><si><r><t>De</t></r><r><t>ux</t></r></si></sst>"#)
                .unwrap();
            let bytes = zip.finish().unwrap().into_inner();
            extract(Path::new("a.xlsx"), XLSX, &bytes)
        };
        assert_eq!(read("0").as_deref(), Some("Un"));
        assert_eq!(read("1").as_deref(), Some("Deux"));
        for index in ["2", "18446744073709551615"] {
            assert_eq!(read(index), None, "{index}");
        }
    }

    #[test]
    fn old_excel_files_are_skipped_without_opening_them() {
        let path = Path::new("a.xls");
        let ole = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
        assert!(handles(path, "application/vnd.ms-excel"), "it is logged");
        assert_eq!(extract(path, "application/vnd.ms-excel", &ole), None);
        // The same bytes under another name do not reach the .xls parser either.
        assert_eq!(extract(Path::new("a.xlsx"), XLSX, &ole), None);
    }

    #[test]
    fn padding_does_not_hide_the_text_after_it() {
        let padding = " \0\n".repeat(MAX_CHARS * 2);
        let xml = format!("<w:p><w:t>{padding}</w:t></w:p><w:p><w:t>Fin</w:t></w:p>");
        let bytes = zip_of(&[("word/document.xml", &xml)]);
        assert_eq!(docx(&bytes).as_deref(), Some("Fin"));

        // One long shared string under many cells stops, instead of being read for each of them.
        let mut text = Text::default();
        while !text.is_full() {
            text.push(&padding);
        }
        assert_eq!(text.out, "");
    }

    #[test]
    fn broken_files_and_other_types_give_nothing() {
        let good = zip_of(&[("word/document.xml", "<w:p><w:t>a</w:t></w:p>")]);
        assert_eq!(docx(&good).as_deref(), Some("a"));
        assert_eq!(docx(&good[..good.len() / 2]), None);
        assert_eq!(docx(b"PK\x03\x04 not a zip"), None);
        assert_eq!(docx(&zip_of(&[("other.xml", "")])), None);
        assert_eq!(docx(&zip_of(&[("word/document.xml", "<a></b>")])), None);
        for name in ["a.xlsx", "a.xls", "a.ods"] {
            assert_eq!(extract(Path::new(name), "", b"PK\x03\x04 no"), None);
            assert_eq!(extract(Path::new(name), "", &good), None);
            assert_eq!(extract(Path::new(name), "", b""), None);
        }
        assert_eq!(extract(Path::new("a.zip"), "application/zip", &good), None);
    }

    #[test]
    fn a_zip_over_budget_is_refused_before_it_is_read() {
        let names: Vec<String> = (0..MAX_ZIP_ENTRIES).map(|i| format!("{i}")).collect();
        let mut parts = vec![("word/document.xml", "<w:p><w:t>a</w:t></w:p>")];
        parts.extend(names.iter().map(|n| (n.as_str(), "")));
        assert_eq!(docx(&zip_of(&parts)), None);
        parts.pop();
        assert_eq!(docx(&zip_of(&parts)).as_deref(), Some("a"));

        let zeros = "\0".repeat(MAX_ZIP_UNCOMPRESSED as usize);
        let bomb = zip_of(&[parts[0], ("word/media/image1.png", &zeros)]);
        assert!(bomb.len() < 1024 * 1024);
        assert_eq!(docx(&bomb), None);
        assert_eq!(extract(Path::new("a.xlsx"), XLSX, &bomb), None);
    }

    #[test]
    fn long_documents_are_cut() {
        let long = "<w:p><w:t>é</w:t></w:p>".repeat(MAX_DOCX_BLOCKS + 10);
        let bytes = zip_of(&[("word/document.xml", &long)]);
        assert_eq!(docx(&bytes).unwrap().lines().count(), MAX_DOCX_BLOCKS);

        let wide = format!("<w:p><w:t>{}</w:t></w:p>", "é".repeat(MAX_CHARS + 10));
        let bytes = zip_of(&[("word/document.xml", &wide)]);
        assert_eq!(docx(&bytes).unwrap().chars().count(), MAX_CHARS);

        let row = format!("<row>{}</row>", "<c><v>1</v></c>".repeat(100));
        let bytes = xlsx(&row.repeat(MAX_SHEET_CELLS / 100 + 5));
        let text = extract(Path::new("a.xlsx"), XLSX, &bytes).unwrap();
        assert_eq!(text.split_whitespace().count(), MAX_SHEET_CELLS);
    }
}
