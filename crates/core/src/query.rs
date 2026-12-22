use rusqlite::{Connection, OptionalExtension, functions::FunctionFlags, params, types::Value};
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

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TagLogic {
    /// Preserve the original v1 rule: excluded tags are always global.
    #[default]
    GlobalExclude,
    /// Combine individual positive and negative tag predicates with AND/OR.
    Signed,
}

impl TagLogic {
    fn is_default(value: &Self) -> bool {
        *value == Self::default()
    }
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
    #[serde(default, skip_serializing_if = "TagLogic::is_default")]
    pub tag_logic: TagLogic,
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
            tag_logic: TagLogic::default(),
            types: Vec::new(),
            favorite: false,
            untagged: false,
            collection: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum CatalogSort {
    #[default]
    Id,
    Newest,
    Oldest,
    Name,
    NameDesc,
    Size,
    Type,
}

impl CatalogSort {
    fn is_default(value: &Self) -> bool {
        *value == Self::default()
    }

    fn keys(self) -> (&'static str, &'static str, &'static str, &'static str) {
        const NONE: &str = "CAST(0 AS INTEGER)";
        const NAME: &str = "rfs_fold(c.name)";
        const KIND: &str = "CASE WHEN c.media_type='gif' THEN 0
            WHEN c.media_type IN ('jpeg','png','webp','heic','heif') THEN 1
            WHEN c.media_type IN ('mp4','webm') THEN 2 ELSE 3 END";
        match self {
            Self::Id => ("c.id", NONE, "ASC", ">"),
            Self::Newest => ("c.created_at", NONE, "DESC", "<"),
            Self::Oldest => ("c.created_at", NONE, "ASC", ">"),
            Self::Name => (NAME, NONE, "ASC", ">"),
            Self::NameDesc => (NAME, NONE, "DESC", "<"),
            Self::Size => ("coalesce(c.byte_size,-1)", NONE, "DESC", "<"),
            Self::Type => (KIND, NAME, "ASC", ">"),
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
    #[serde(default, skip_serializing_if = "CatalogSort::is_default")]
    pub sort: CatalogSort,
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

#[derive(Debug, Serialize)]
pub struct SelectionItem {
    pub id: String,
    pub tags: Vec<String>,
    pub collections: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct CatalogSelection {
    pub catalog_revision: i64,
    pub items: Vec<SelectionItem>,
    pub total: i64,
    pub next_page: Option<Page>,
}

struct IdPage {
    revision: i64,
    ids: Vec<String>,
    total: i64,
    next_page: Option<Page>,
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
 AND (CASE WHEN json_extract(?1,'$.tag_logic')='signed' THEN
    CASE WHEN json_array_length(?1,'$.include')+json_array_length(?1,'$.exclude')=0 THEN 1
      WHEN json_extract(?1,'$.match')='OR' THEN
        EXISTS(SELECT 1 FROM card_tags ct JOIN json_each(?1,'$.include') inc
            ON inc.value=ct.tag_id WHERE ct.card_id=c.id)
        OR EXISTS(SELECT 1 FROM json_each(?1,'$.exclude') ex
            WHERE NOT EXISTS(SELECT 1 FROM card_tags ct WHERE ct.card_id=c.id AND ct.tag_id=ex.value))
      ELSE NOT EXISTS(SELECT 1 FROM json_each(?1,'$.include') inc
            WHERE NOT EXISTS(SELECT 1 FROM card_tags ct WHERE ct.card_id=c.id AND ct.tag_id=inc.value))
        AND NOT EXISTS(SELECT 1 FROM card_tags ct JOIN json_each(?1,'$.exclude') ex
            ON ex.value=ct.tag_id WHERE ct.card_id=c.id)
    END
 ELSE NOT EXISTS(SELECT 1 FROM card_tags ct JOIN json_each(?1,'$.exclude') ex ON ex.value=ct.tag_id WHERE ct.card_id=c.id)
 AND (json_array_length(?1,'$.include')=0
    OR (json_extract(?1,'$.match')='AND' AND NOT EXISTS(SELECT 1 FROM json_each(?1,'$.include') inc
        WHERE NOT EXISTS(SELECT 1 FROM card_tags ct WHERE ct.card_id=c.id AND ct.tag_id=inc.value)))
    OR (json_extract(?1,'$.match')='OR' AND EXISTS(SELECT 1 FROM card_tags ct JOIN json_each(?1,'$.include') inc
        ON inc.value=ct.tag_id WHERE ct.card_id=c.id))) END)";

fn page_ids(
    connection: &Connection,
    library: &Library,
    query: &QuerySpec,
    page: &Page,
    sort: CatalogSort,
) -> Result<IdPage, Error> {
    if !(1..=500).contains(&page.limit) {
        return Err(invalid("Page limit must be between 1 and 500"));
    }
    let revision = db::metadata(connection)?.0;
    if let Some(cursor) = &page.cursor {
        if cursor.query != *query
            || cursor.sort != sort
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
    validate(connection, query)?;
    connection.create_scalar_function(
        "rfs_fold",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| Ok(tags::fold(&ctx.get::<String>(0)?)),
    )?;
    let mut normalized = query.clone();
    normalized.text = tags::fold(query.text.trim());
    let json = serde_json::to_string(&normalized).map_err(|error| invalid(error.to_string()))?;
    let (key, subkey, direction, compare) = sort.keys();
    let mut after = None;
    let (key_value, subkey_value) = if let Some(cursor) = &page.cursor {
        let keys = connection
            .query_row(
                &format!("SELECT {key},{subkey} {MATCHES} AND c.id=?2"),
                params![json, cursor.after],
                |row| Ok((row.get::<_, Value>(0)?, row.get::<_, Value>(1)?)),
            )
            .optional()?
            .ok_or_else(|| invalid("Cursor item is not in this query"))?;
        after = Some(cursor.after.as_str());
        keys
    } else {
        (Value::Null, Value::Null)
    };
    let total: i64 =
        connection.query_row(&format!("SELECT count(*) {MATCHES}"), [&json], |row| {
            row.get(0)
        })?;
    let mut ids = if sort == CatalogSort::Id {
        // Preserve the established ID-keyset API and its inexpensive index scan.
        connection
            .prepare(&format!(
                "SELECT c.id {MATCHES} AND c.id>?2 ORDER BY c.id LIMIT ?3"
            ))?
            .query_map(params![json, after.unwrap_or(""), page.limit + 1], |row| {
                row.get::<_, String>(0)
            })?
            .collect::<Result<Vec<_>, _>>()?
    } else {
        connection
            .prepare(&format!(
                "SELECT c.id {MATCHES}
                 AND (?2 IS NULL OR ({key},{subkey}) {compare} (?3,?4)
                    OR (({key},{subkey})=(?3,?4) AND c.id>?2))
                 ORDER BY {key} {direction},{subkey} {direction},c.id ASC LIMIT ?5"
            ))?
            .query_map(
                params![json, after, key_value, subkey_value, page.limit + 1],
                |row| row.get::<_, String>(0),
            )?
            .collect::<Result<Vec<_>, _>>()?
    };
    let next_page = if ids.len() > page.limit as usize {
        ids.truncate(page.limit as usize);
        Some(Page {
            limit: page.limit,
            cursor: Some(PageCursor {
                after: ids.last().unwrap().clone(),
                revision,
                library_id: library.id.clone(),
                query: query.clone(),
                sort,
            }),
        })
    } else {
        None
    };
    Ok(IdPage {
        revision,
        ids,
        total,
        next_page,
    })
}

pub(crate) fn search_ordered(
    connection: &Connection,
    library: &Library,
    query: &QuerySpec,
    page: &Page,
    sort: CatalogSort,
) -> Result<SearchResult, Error> {
    let found = page_ids(connection, library, query, page, sort)?;
    let items = found
        .ids
        .iter()
        .map(|id| item::read(connection, id))
        .collect::<Result<_, _>>()?;
    Ok(SearchResult {
        query_version: 1,
        catalog_revision: found.revision,
        items,
        total: found.total,
        next_page: found.next_page,
    })
}

pub(crate) fn selection_ordered(
    connection: &Connection,
    library: &Library,
    query: &QuerySpec,
    page: &Page,
    sort: CatalogSort,
) -> Result<CatalogSelection, Error> {
    let found = page_ids(connection, library, query, page, sort)?;
    let mut tags =
        connection.prepare("SELECT tag_id FROM card_tags WHERE card_id=?1 ORDER BY tag_id")?;
    let mut collections = connection.prepare(
        "SELECT collection_id FROM collection_cards WHERE card_id=?1 ORDER BY collection_id",
    )?;
    let mut items = Vec::with_capacity(found.ids.len());
    for id in found.ids {
        let tags = tags
            .query_map([&id], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        let collections = collections
            .query_map([&id], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        items.push(SelectionItem {
            id,
            tags,
            collections,
        });
    }
    Ok(CatalogSelection {
        catalog_revision: found.revision,
        items,
        total: found.total,
        next_page: found.next_page,
    })
}

impl Library {
    pub fn search(&self, query: &QuerySpec, page: &Page) -> Result<SearchResult, Error> {
        self.search_ordered(query, page, CatalogSort::Id)
    }

    pub fn search_ordered(
        &self,
        query: &QuerySpec,
        page: &Page,
        sort: CatalogSort,
    ) -> Result<SearchResult, Error> {
        self.catalog_read(|tx| search_ordered(tx, self, query, page, sort))
    }

    pub fn selection_ordered(
        &self,
        query: &QuerySpec,
        page: &Page,
        sort: CatalogSort,
    ) -> Result<CatalogSelection, Error> {
        self.catalog_read(|tx| selection_ordered(tx, self, query, page, sort))
    }
}
