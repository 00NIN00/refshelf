use rusqlite::{Connection, functions::FunctionFlags, params};
use serde::{Deserialize, Serialize};

use crate::{Error, ErrorCode, ItemInfo, Library, catalog, db, item, tags};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum MatchMode {
    #[default]
    #[serde(rename = "AND")]
    And,
    #[serde(rename = "OR")]
    Or,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct QuerySpec {
    pub version: u32,
    pub text: String,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    #[serde(rename = "match")]
    pub match_mode: MatchMode,
    pub types: Vec<String>,
    pub favorite: bool,
    pub untagged: bool,
    pub collection: Option<String>,
}

impl Default for QuerySpec {
    fn default() -> Self {
        Self {
            version: 1,
            text: String::new(),
            include: Vec::new(),
            exclude: Vec::new(),
            match_mode: MatchMode::And,
            types: Vec::new(),
            favorite: false,
            untagged: false,
            collection: None,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PageCursor {
    pub after: String,
    pub revision: i64,
    pub library_id: String,
    pub query: QuerySpec,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Page {
    pub limit: u32,
    pub cursor: Option<PageCursor>,
}
impl Default for Page {
    fn default() -> Self {
        Self {
            limit: 100,
            cursor: None,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct SearchResult {
    pub query_version: u32,
    pub catalog_revision: i64,
    pub items: Vec<ItemInfo>,
    pub total: i64,
    pub next_page: Option<Page>,
}

fn invalid(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::InvalidQuery, message)
}

pub(crate) fn validate(connection: &Connection, query: &QuerySpec) -> Result<(), Error> {
    if query.version != 1 {
        return Err(invalid("Unsupported QuerySpec version; expected 1"));
    }
    if query.text.contains('\0') {
        return Err(invalid("Search text cannot contain NUL"));
    }
    if query
        .types
        .iter()
        .any(|kind| !matches!(kind.as_str(), "image" | "gif" | "video"))
    {
        return Err(invalid("Types must be image, gif or video"));
    }
    if query.include.iter().any(|id| query.exclude.contains(id)) {
        return Err(invalid("A tag cannot be both included and excluded"));
    }
    catalog::require_assignments(connection, &query.include, &[])?;
    catalog::require_assignments(connection, &query.exclude, &[])?;
    if let Some(id) = &query.collection {
        catalog::require_entity(connection, "manual_collections", id)?;
    }
    Ok(())
}

// shortcut: text scans the catalog; add an index only after P09 measurements justify it.
const MATCHES: &str = "FROM cards c WHERE c.state!='archived'
 AND (json_extract(?1,'$.collection') IS NULL OR EXISTS(
    SELECT 1 FROM collection_cards cc WHERE cc.card_id=c.id AND cc.collection_id=json_extract(?1,'$.collection')))
 AND (json_extract(?1,'$.text')='' OR instr(rfs_fold(c.name),json_extract(?1,'$.text'))>0
    OR instr(rfs_fold(c.note),json_extract(?1,'$.text'))>0 OR EXISTS(
        SELECT 1 FROM card_tags ct JOIN tags t ON t.id=ct.tag_id WHERE ct.card_id=c.id
        AND instr(rfs_fold(t.name),json_extract(?1,'$.text'))>0))
 AND (json_array_length(?1,'$.types')=0 OR EXISTS(SELECT 1 FROM json_each(?1,'$.types') ty
    WHERE ty.value=CASE WHEN c.media_type IN ('mp4','webm') THEN 'video'
        WHEN c.media_type='gif' THEN 'gif' WHEN c.media_type IN ('jpeg','png','webp','heic','heif') THEN 'image' END))
 AND (NOT json_extract(?1,'$.favorite') OR c.favorite=1)
 AND (NOT json_extract(?1,'$.untagged') OR NOT EXISTS(SELECT 1 FROM card_tags WHERE card_id=c.id))
 AND NOT EXISTS(SELECT 1 FROM card_tags ct JOIN json_each(?1,'$.exclude') ex ON ex.value=ct.tag_id WHERE ct.card_id=c.id)
 AND (json_array_length(?1,'$.include')=0
    OR (json_extract(?1,'$.match')='AND' AND NOT EXISTS(SELECT 1 FROM json_each(?1,'$.include') inc
        WHERE NOT EXISTS(SELECT 1 FROM card_tags ct WHERE ct.card_id=c.id AND ct.tag_id=inc.value)))
    OR (json_extract(?1,'$.match')='OR' AND EXISTS(SELECT 1 FROM card_tags ct JOIN json_each(?1,'$.include') inc
        ON inc.value=ct.tag_id WHERE ct.card_id=c.id)))";

pub(crate) fn search(
    connection: &Connection,
    library: &Library,
    query: &QuerySpec,
    page: &Page,
) -> Result<SearchResult, Error> {
    validate(connection, query)?;
    if !(1..=500).contains(&page.limit) {
        return Err(invalid("Page limit must be between 1 and 500"));
    }
    let revision = db::metadata(connection)?.0;
    if let Some(cursor) = &page.cursor {
        if cursor.query != *query
            || cursor.library_id != library.id
            || cursor.revision < 0
            || cursor.after.is_empty()
        {
            return Err(invalid(
                "Cursor belongs to another query/library or is malformed",
            ));
        }
        if cursor.revision != revision {
            return Err(Error::new(
                ErrorCode::StalePage,
                "Catalog changed; restart from the first page",
            ));
        }
    }
    connection.create_scalar_function(
        "rfs_fold",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| Ok(tags::fold(&ctx.get::<String>(0)?)),
    )?;
    let mut normalized = query.clone();
    normalized.text = tags::fold(query.text.trim());
    let json = serde_json::to_string(&normalized).map_err(|error| invalid(error.to_string()))?;
    if let Some(cursor) = &page.cursor {
        let matches: bool = connection.query_row(
            &format!("SELECT EXISTS(SELECT 1 {MATCHES} AND c.id=?2)"),
            params![json, cursor.after],
            |row| row.get(0),
        )?;
        if !matches {
            return Err(invalid("Cursor item is not in this query"));
        }
    }
    let total: i64 =
        connection.query_row(&format!("SELECT count(*) {MATCHES}"), [&json], |row| {
            row.get(0)
        })?;
    let after = page
        .cursor
        .as_ref()
        .map(|cursor| cursor.after.as_str())
        .unwrap_or("");
    let ids = connection
        .prepare(&format!(
            "SELECT c.id {MATCHES} AND c.id>?2 ORDER BY c.id LIMIT ?3"
        ))?
        .query_map(params![json, after, page.limit + 1], |row| {
            row.get::<_, String>(0)
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let more = ids.len() > page.limit as usize;
    let mut items = Vec::new();
    for id in ids.iter().take(page.limit as usize) {
        items.push(item::read(connection, id)?);
    }
    let next_page = if more {
        Some(Page {
            limit: page.limit,
            cursor: Some(PageCursor {
                after: items.last().unwrap().id.clone(),
                revision,
                library_id: library.id.clone(),
                query: query.clone(),
            }),
        })
    } else {
        None
    };
    Ok(SearchResult {
        query_version: 1,
        catalog_revision: revision,
        items,
        total,
        next_page,
    })
}

impl Library {
    pub fn search(&self, query: &QuerySpec, page: &Page) -> Result<SearchResult, Error> {
        self.catalog_read(|tx| search(tx, self, query, page))
    }
}
