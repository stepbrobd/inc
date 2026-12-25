//! The fields of the search index and the documents of an entry

use tantivy::TantivyDocument;
use tantivy::schema::{
    Field, IndexRecordOption, STORED, STRING, Schema, TextFieldIndexing, TextOptions,
};

use super::analyzer::{IDENT, PROSE};
use crate::entry::frontmatter::{self, Value};
use crate::sections;

/// The value of `status` for an entry without one
pub const NO_STATUS: &str = "none";

/// One document per chunk of a section, with the metadata of its entry on each
#[derive(Debug, Clone, Copy)]
pub struct Fields {
    /// Raw and stored, as are `kind` and `status`
    pub path: Field,
    pub path_text: Field,
    /// The path, its file name and the name without `.md`, each whole
    pub path_ident: Field,
    /// Raw, the directory below `projects/` or `ideas/`, absent elsewhere
    pub project: Field,
    pub kind: Field,
    /// [`NO_STATUS`] when the entry has none
    pub status: Field,
    /// Raw, one value per tag
    pub tag: Field,
    pub tags_text: Field,
    pub title: Field,
    /// The heading and those above it, outermost first
    pub headings: Field,
    pub body: Field,
    pub ident: Field,
    /// Stored only, as are the fields below, and absent for an entry without a body
    pub section_id: Field,
    /// First line of the chunk, counted from 1
    pub start_line: Field,
    pub updated: Field,
    /// Size of the entry
    pub entry_bytes: Field,
}

/// The schema of the index with its fields
pub fn schema() -> (Schema, Fields) {
    // positions everywhere, since a phrase over a field without them is an error
    let text = |analyzer| {
        TextOptions::default().set_indexing_options(
            TextFieldIndexing::default()
                .set_tokenizer(analyzer)
                .set_index_option(IndexRecordOption::WithFreqsAndPositions),
        )
    };
    let mut schema = Schema::builder();
    let fields = Fields {
        path: schema.add_text_field("path", STRING | STORED),
        path_text: schema.add_text_field("path_text", text(PROSE)),
        path_ident: schema.add_text_field("path_ident", text(IDENT)),
        project: schema.add_text_field("project", STRING),
        kind: schema.add_text_field("kind", STRING | STORED),
        status: schema.add_text_field("status", STRING | STORED),
        tag: schema.add_text_field("tag", STRING),
        tags_text: schema.add_text_field("tags_text", text(PROSE)),
        title: schema.add_text_field("title", text(PROSE) | STORED),
        headings: schema.add_text_field("headings", text(PROSE) | STORED),
        body: schema.add_text_field("body", text(PROSE) | STORED),
        ident: schema.add_text_field("ident", text(IDENT)),
        section_id: schema.add_text_field("section_id", STORED),
        start_line: schema.add_u64_field("start_line", STORED),
        updated: schema.add_text_field("updated", STORED),
        entry_bytes: schema.add_u64_field("entry_bytes", STORED),
    };
    (schema.build(), fields)
}

/// The documents of the entry at `path`, whose frontmatter is read as far as it goes
pub fn documents(
    fields: &Fields,
    path: &str,
    text: &str,
    section_bytes: usize,
) -> Vec<TantivyDocument> {
    let lines: Vec<&str> = text.lines().collect();
    // problems are left to check, and without a frontmatter all of the text is body
    let (fm, body) = frontmatter::parse(path, &lines, &mut Vec::new()).unwrap_or_default();
    let mut entry = TantivyDocument::default();
    entry.add_text(fields.path, path);
    entry.add_text(fields.path_text, path);
    let name = path.rsplit('/').next().unwrap_or(path);
    for ident in [path, name, name.trim_end_matches(".md")] {
        entry.add_text(fields.path_ident, ident);
    }
    // the path decides, as check has the frontmatter agree with it
    if let ["projects" | "ideas", project, _, ..] = path.split('/').collect::<Vec<_>>()[..] {
        entry.add_text(fields.project, project);
    }
    if let Some(title) = scalar(&fm, "title") {
        entry.add_text(fields.title, title);
    }
    if let Some(kind) = scalar(&fm, "kind") {
        entry.add_text(fields.kind, kind);
    }
    entry.add_text(fields.status, scalar(&fm, "status").unwrap_or(NO_STATUS));
    if let Some(Value::List(tags)) = fm.get("tags") {
        for tag in tags.iter().flatten() {
            entry.add_text(fields.tag, tag);
            entry.add_text(fields.tags_text, tag);
        }
    }
    if let Some(updated) = scalar(&fm, "updated") {
        entry.add_text(fields.updated, updated);
    }
    entry.add_u64(fields.entry_bytes, text.len() as u64);

    let sections = sections::split(&lines, body);
    if sections.is_empty() {
        // no body, so the entry is found by its metadata alone
        entry.add_text(fields.body, "");
        entry.add_u64(fields.start_line, 1);
        return vec![entry];
    }
    let mut documents = Vec::new();
    for section in sections {
        for chunk in sections::chunks(&lines, &section, section_bytes) {
            let body = lines[chunk.start - 1..chunk.end].join("\n");
            let mut document = entry.clone();
            document.add_text(fields.headings, section.heading_path.join(" > "));
            document.add_text(fields.ident, &body);
            document.add_text(fields.body, body);
            document.add_text(fields.section_id, chunk.section_id);
            document.add_u64(fields.start_line, chunk.start as u64);
            documents.push(document);
        }
    }
    documents
}

fn scalar<'a>(fm: &'a frontmatter::Frontmatter, key: &str) -> Option<&'a str> {
    match fm.get(key) {
        Some(Value::Scalar(value)) => value.as_deref(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use tantivy::schema::Value as _;

    use super::*;

    #[test]
    fn a_document_per_chunk_with_the_entry_on_each() {
        let text = "---\ntitle: Notes\nkind: fact\ntags: [one, two]\nupdated: 2026-01-02\n---\n\n# A\n\n## B\n\naaaa\n\nbbbb\n";
        let (_, f) = schema();
        let documents = documents(&f, "ideas/gamma/notes.md", text, 8);
        let texts = |doc: &TantivyDocument, field| -> Vec<String> {
            doc.get_all(field)
                .map(|value| value.as_str().unwrap().to_owned())
                .collect()
        };
        let number = |doc: &TantivyDocument, field| doc.get_first(field).unwrap().as_u64();
        for doc in &documents {
            assert_eq!(texts(doc, f.path), ["ideas/gamma/notes.md"]);
            assert_eq!(texts(doc, f.project), ["gamma"]);
            assert_eq!(texts(doc, f.kind), ["fact"]);
            assert_eq!(texts(doc, f.status), [NO_STATUS]);
            assert_eq!(texts(doc, f.tag), ["one", "two"]);
            assert_eq!(texts(doc, f.title), ["Notes"]);
            assert_eq!(texts(doc, f.updated), ["2026-01-02"]);
            assert_eq!(number(doc, f.entry_bytes), Some(text.len() as u64));
        }
        let chunks: Vec<_> = documents
            .iter()
            .map(|doc| {
                let at = number(doc, f.start_line).unwrap();
                let id = texts(doc, f.section_id).remove(0);
                (
                    at,
                    id,
                    texts(doc, f.headings).remove(0),
                    texts(doc, f.body).remove(0),
                )
            })
            .collect();
        let chunk = |at, id: &str, headings: &str, body: &str| {
            (at, id.to_owned(), headings.to_owned(), body.to_owned())
        };
        assert_eq!(
            chunks,
            [
                chunk(7, "a", "A", "\n# A\n"),
                chunk(10, "b", "A > B", "## B\n"),
                chunk(12, "b", "A > B", "aaaa\n"),
                chunk(14, "b", "A > B", "bbbb"),
            ]
        );
    }

    #[test]
    fn an_entry_without_a_body_is_one_document() {
        let (_, f) = schema();
        let text = "---\ntitle: Notes\ntags: [one]\n---\n";
        let documents = documents(&f, "projects/alpha/notes.md", text, 8);
        assert_eq!(documents.len(), 1);
        for (field, want) in [
            (f.path, "projects/alpha/notes.md"),
            (f.project, "alpha"),
            (f.title, "Notes"),
            (f.tags_text, "one"),
            (f.body, ""),
        ] {
            let value = documents[0].get_first(field).unwrap();
            assert_eq!(value.as_str(), Some(want));
        }
        // no section to read more of
        assert!(documents[0].get_first(f.section_id).is_none());
        assert!(documents[0].get_first(f.start_line).is_some());
    }
}
