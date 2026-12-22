use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::{
    Error, ErrorCode, Library, NamedEntity, Page, QuerySpec, SearchResult, catalog, query,
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SmartCollection {
    pub id: String,
    pub name: String,
    pub query: QuerySpec,
}

fn smart(connection: &Connection, id: &str) -> Result<SmartCollection, Error> {
    let (name, json): (String, String) = connection
        .query_row(
            "SELECT name,query FROM smart_collections WHERE id=?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| {
            Error::new(
                ErrorCode::InvalidAssignment,
                format!("Unknown smart collection ID: {id}"),
            )
        })?;
    let query = serde_json::from_str(&json).map_err(|error| {
        Error::new(
            ErrorCode::InvalidCatalog,
            format!("Invalid saved query: {error}"),
        )
    })?;
    Ok(SmartCollection {
        id: id.into(),
        name,
        query,
    })
}

pub(crate) fn dependents(
    connection: &Connection,
    id: &str,
    tag: bool,
) -> Result<Vec<SmartCollection>, Error> {
    let mut dependencies = Vec::new();
    for entity in catalog::list(connection, "smart_collections")? {
        let saved = smart(connection, &entity.id)?;
        if (tag
            && (saved.query.include.iter().any(|value| value == id)
                || saved.query.exclude.iter().any(|value| value == id)))
            || (!tag && saved.query.collection.as_deref() == Some(id))
        {
            dependencies.push(saved);
        }
    }
    Ok(dependencies)
}

pub(crate) fn require_no_dependents(
    connection: &Connection,
    id: &str,
    tag: bool,
) -> Result<(), Error> {
    let dependencies = dependents(connection, id, tag)?;
    if !dependencies.is_empty() {
        return Err(Error::new(
            ErrorCode::DependencyConflict,
            format!(
                "Change or delete these smart collections first: {}",
                dependencies
                    .into_iter()
                    .map(|saved| format!("{} ({})", saved.name, saved.id))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
    Ok(())
}

impl Library {
    pub fn collections(&self) -> Result<Vec<NamedEntity>, Error> {
        self.catalog_read(|tx| catalog::list(tx, "manual_collections"))
    }
    pub fn create_collection(&self, value: &str) -> Result<NamedEntity, Error> {
        let name = catalog::name(value)?;
        self.catalog_write(|tx| {
            let id = catalog::new_id(tx)?;
            tx.execute(
                "INSERT INTO manual_collections VALUES(?1,?2)",
                params![id, name],
            )?;
            Ok(NamedEntity { id, name })
        })
    }
    pub fn rename_collection(&self, id: &str, value: &str) -> Result<NamedEntity, Error> {
        let name = catalog::name(value)?;
        self.catalog_write(|tx| {
            catalog::require_entity(tx, "manual_collections", id)?;
            tx.execute(
                "UPDATE manual_collections SET name=?2 WHERE id=?1",
                params![id, name],
            )?;
            catalog::entity(tx, "manual_collections", id)
        })
    }
    pub fn delete_collection(&self, id: &str) -> Result<(), Error> {
        self.catalog_write(|tx| {
            catalog::require_entity(tx, "manual_collections", id)?;
            require_no_dependents(tx, id, false)?;
            tx.execute("DELETE FROM manual_collections WHERE id=?1", [id])?;
            Ok(())
        })
    }
    pub fn smart_collections(&self) -> Result<Vec<SmartCollection>, Error> {
        self.catalog_read(|tx| {
            catalog::list(tx, "smart_collections")?
                .iter()
                .map(|entity| smart(tx, &entity.id))
                .collect()
        })
    }
    pub fn create_smart_collection(
        &self,
        value: &str,
        query: &QuerySpec,
    ) -> Result<SmartCollection, Error> {
        let name = catalog::name(value)?;
        self.catalog_write(|tx| {
            query::validate(tx, query)?;
            let id = catalog::new_id(tx)?;
            let json = serde_json::to_string(query)
                .map_err(|error| Error::new(ErrorCode::InvalidQuery, error.to_string()))?;
            tx.execute(
                "INSERT INTO smart_collections VALUES(?1,?2,?3)",
                params![id, name, json],
            )?;
            smart(tx, &id)
        })
    }
    pub fn update_smart_collection(
        &self,
        id: &str,
        value: &str,
        query: &QuerySpec,
    ) -> Result<SmartCollection, Error> {
        let name = catalog::name(value)?;
        self.catalog_write(|tx| {
            catalog::require_entity(tx, "smart_collections", id)?;
            query::validate(tx, query)?;
            let json = serde_json::to_string(query)
                .map_err(|error| Error::new(ErrorCode::InvalidQuery, error.to_string()))?;
            tx.execute(
                "UPDATE smart_collections SET name=?2,query=?3 WHERE id=?1",
                params![id, name, json],
            )?;
            smart(tx, id)
        })
    }
    pub fn delete_smart_collection(&self, id: &str) -> Result<(), Error> {
        self.catalog_write(|tx| {
            catalog::require_entity(tx, "smart_collections", id)?;
            tx.execute("DELETE FROM smart_collections WHERE id=?1", [id])?;
            Ok(())
        })
    }

    pub fn search_smart_collection(&self, id: &str, page: &Page) -> Result<SearchResult, Error> {
        self.search_smart_collection_ordered(id, page, crate::CatalogSort::Id)
    }

    pub fn search_smart_collection_ordered(
        &self,
        id: &str,
        page: &Page,
        sort: crate::CatalogSort,
    ) -> Result<SearchResult, Error> {
        self.catalog_read(|tx| query::search_ordered(tx, self, &smart(tx, id)?.query, page, sort))
    }

    pub fn search_smart_collection_last(
        &self,
        id: &str,
        page: &Page,
        sort: crate::CatalogSort,
    ) -> Result<SearchResult, Error> {
        self.catalog_read(|tx| query::search_last(tx, self, &smart(tx, id)?.query, page, sort))
    }

    pub fn select_smart_collection_ordered(
        &self,
        id: &str,
        page: &Page,
        sort: crate::CatalogSort,
    ) -> Result<crate::CatalogSelection, Error> {
        self.catalog_read(|tx| {
            query::selection_ordered(tx, self, &smart(tx, id)?.query, page, sort)
        })
    }
}
