//! Synthetic, in-memory catalog only. Run release-mode with --ignored and
//! --nocapture; REFSHELF_PERF_LARGE=1 also includes 100,000 metadata rows.

use rusqlite::{Connection, params};
use serde_json::json;
use std::{collections::HashSet, time::Instant};

use crate::{CatalogSort, Library, MatchMode, Page, QuerySpec, TagLogic, db, query};

const ID: &str = "93db4563baa440f3994aa209292f0f09";

fn seed(count: usize) -> (Connection, Library) {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF;")
        .unwrap();
    db.execute_batch(include_str!("schema.sql")).unwrap();
    for sql in db::MIGRATIONS {
        db.execute_batch(sql).unwrap();
    }
    let tx = db.transaction().unwrap();
    tx.execute(
        "INSERT INTO library(singleton,id,revision) VALUES(1,?1,42)",
        [ID],
    )
    .unwrap();
    tx.execute(
        "INSERT INTO sources(id,path,availability) VALUES ('source0','C:/synthetic-ref-shelf','online')",
        [],
    )
    .unwrap();
    for i in 0..64 {
        tx.execute(
            "INSERT INTO tags VALUES (?1,?2,?2)",
            params![format!("t{i:02}"), format!("tag-{i:02}")],
        )
        .unwrap();
    }
    for i in 0..16 {
        tx.execute(
            "INSERT INTO manual_collections VALUES (?1,?2)",
            params![format!("c{i:02}"), format!("collection-{i:02}")],
        )
        .unwrap();
    }
    tx.execute(
        "WITH RECURSIVE series(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM series WHERE i+1<?1)
         INSERT INTO cards(
            id,name,note,media_type,byte_size,width,height,created_at,state,favorite,own_path,external_path)
         SELECT printf('item-%06d',i),
            CASE WHEN i%11=0 THEN printf('Школа %06d',i)
              WHEN i%17=0 THEN printf('Mapa de referencia %06d',i)
              ELSE printf('Reference %06d',(i*7919)%?1) END,
            CASE WHEN i%19=0 THEN 'Школа: заметка о цвете и композиции'
              WHEN i%4=0 THEN 'Study for lighting and material' ELSE '' END,
            CASE i%7 WHEN 0 THEN 'jpeg' WHEN 1 THEN 'png' WHEN 2 THEN 'webp'
             WHEN 3 THEN 'gif' WHEN 4 THEN 'mp4' WHEN 5 THEN 'webm' ELSE 'jpeg' END,
            50000+((i*104729)%30000000),800+(i%7)*192,540+(i%5)*216,
            datetime('2020-01-01',printf('+%d seconds',(i*1747)%864000)),
            CASE WHEN i%47=0 THEN 'archived' WHEN i%37=0 THEN 'missing' ELSE 'available' END,
            i%9=0,
            CASE WHEN i%5!=0 THEN printf('media/%06d/original.assets',i) END,
            CASE WHEN i%5=0 THEN printf('C:/synthetic-ref-shelf/source-%06d.assets',i) END
         FROM series",
        [count as i64],
    )
    .unwrap();
    tx.execute(
        "WITH RECURSIVE series(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM series WHERE i+1<?1)
         INSERT OR IGNORE INTO card_tags
         SELECT printf('item-%06d',i),printf('t%02d',(i+j)%64)
         FROM series CROSS JOIN (SELECT 0 AS j UNION ALL SELECT 19 UNION ALL SELECT 41)
         WHERE i%6!=0",
        [count as i64],
    )
    .unwrap();
    tx.execute(
        "WITH RECURSIVE series(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM series WHERE i+1<?1)
         INSERT INTO collection_cards
         SELECT printf('c%02d',i%16),printf('item-%06d',i) FROM series WHERE i%4!=0",
        [count as i64],
    )
    .unwrap();
    tx.execute(
        "WITH RECURSIVE series(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM series WHERE i+1<?1)
         INSERT INTO source_files(source_id,path,card_id,availability)
         SELECT 'source0',printf('C:/synthetic-ref-shelf/source-%06d.assets',i),
                printf('item-%06d',i),'available' FROM series WHERE i%5=0",
        [count as i64],
    )
    .unwrap();
    tx.commit().unwrap();
    let library = Library {
        root: Default::default(),
        id: ID.to_owned(),
        writable: false,
    };
    (db, library)
}

fn measure(
    count: usize,
    case: &str,
    repeats: usize,
    sqlite_bytes: u64,
    mut run: impl FnMut() -> (usize, i64, usize),
) {
    let expected = run();
    assert!(expected.0 > 0, "{case}");
    let mut timings = Vec::with_capacity(repeats);
    for _ in 0..repeats {
        let start = Instant::now();
        let actual = run();
        timings.push(start.elapsed().as_secs_f64() * 1_000.0);
        assert_eq!(actual, expected, "{case}");
    }
    timings.sort_by(f64::total_cmp);
    let at = |percent: usize| timings[(repeats * percent).div_ceil(100) - 1];
    println!(
        "P09_RAM {}",
        json!({
            "cards":count,
            "case":case,
            "n":repeats,
            "ms_p50":at(50),
            "ms_p95":at(95),
            "returned":expected.0,
            "total":expected.1,
            "pages":expected.2,
            "sqlite_bytes":sqlite_bytes,
        }),
    );
}

#[test]
#[ignore = "P09 release-mode synthetic SQL benchmark; opt in, no physical media"]
fn p09_ram_catalog() {
    let counts = if std::env::var("REFSHELF_PERF_LARGE").as_deref() == Ok("1") {
        vec![1_000, 10_000, 100_000]
    } else {
        vec![1_000, 10_000]
    };
    for count in counts {
        let (db, library) = seed(count);
        let sqlite_bytes = db
            .query_row("PRAGMA page_count", [], |row| row.get::<_, i64>(0))
            .unwrap()
            * db.query_row("PRAGMA page_size", [], |row| row.get::<_, i64>(0))
                .unwrap();
        let sqlite_bytes = u64::try_from(sqlite_bytes).unwrap();
        let repeats = if count >= 100_000 { 10 } else { 16 };
        if std::env::var("REFSHELF_PERF_TAIL_ONLY").as_deref() == Ok("1") {
            let page = Page {
                limit: 72,
                ..Default::default()
            };
            let query = QuerySpec::default();
            measure(count, "tail_72_newest", repeats, sqlite_bytes, || {
                let found =
                    query::search_last(&db, &library, &query, &page, CatalogSort::Newest).unwrap();
                (found.items.len(), found.total, 1)
            });
            if count <= 10_000 {
                measure(count, "legacy_end_drain_72", 3, sqlite_bytes, || {
                    let mut page = page.clone();
                    let mut pages = 0;
                    let mut rows = 0;
                    let total = loop {
                        let found = query::search_ordered(
                            &db,
                            &library,
                            &query,
                            &page,
                            CatalogSort::Newest,
                        )
                        .unwrap();
                        pages += 1;
                        rows += found.items.len();
                        if let Some(after) = found.next_page {
                            page = after;
                        } else {
                            break found.total;
                        }
                    };
                    assert_eq!(rows, total as usize);
                    (rows, total, pages)
                });
            }
            continue;
        }
        let page = Page {
            limit: 100,
            ..Default::default()
        };
        let plain = QuerySpec::default();
        let first =
            query::search_ordered(&db, &library, &plain, &page, CatalogSort::Newest).unwrap();
        let after = first.next_page.clone().unwrap();
        let first_ids: HashSet<_> = first.items.iter().map(|item| item.id.as_str()).collect();
        let following =
            query::search_ordered(&db, &library, &plain, &after, CatalogSort::Newest).unwrap();
        assert!(
            following
                .items
                .iter()
                .all(|item| !first_ids.contains(item.id.as_str()))
        );
        let tag = QuerySpec {
            include: vec!["t02".into()],
            collection: Some("c02".into()),
            ..Default::default()
        };
        let signed = QuerySpec {
            include: vec!["t02".into()],
            exclude: vec!["t11".into()],
            tag_logic: TagLogic::Signed,
            match_mode: MatchMode::Or,
            ..Default::default()
        };
        let text = QuerySpec {
            text: "ШКОЛА".into(),
            ..Default::default()
        };
        for (case, spec, page, order) in [
            ("plain_id_first", &plain, &page, CatalogSort::Id),
            ("newest_first", &plain, &page, CatalogSort::Newest),
            ("newest_next", &plain, &after, CatalogSort::Newest),
            ("name_first", &plain, &page, CatalogSort::Name),
            ("type_first", &plain, &page, CatalogSort::Type),
            ("text_name_first", &text, &page, CatalogSort::Name),
            ("tag_collection_first", &tag, &page, CatalogSort::Newest),
            ("signed_newest_first", &signed, &page, CatalogSort::Newest),
        ] {
            measure(count, case, repeats, sqlite_bytes, || {
                let found = query::search_ordered(&db, &library, spec, page, order).unwrap();
                (found.items.len(), found.total, 1)
            });
        }
        let selected_page = Page {
            limit: 500,
            ..Default::default()
        };
        measure(count, "selection_page_500", repeats, sqlite_bytes, || {
            let found = query::selection_ordered(
                &db,
                &library,
                &plain,
                &selected_page,
                CatalogSort::Newest,
            )
            .unwrap();
            (found.items.len(), found.total, 1)
        });
        if count <= 10_000 {
            measure(count, "selection_all", 4, sqlite_bytes, || {
                let mut selected = HashSet::with_capacity(count);
                let mut page = selected_page.clone();
                let mut pages = 0;
                let total = loop {
                    let result =
                        query::selection_ordered(&db, &library, &plain, &page, CatalogSort::Newest)
                            .unwrap();
                    pages += 1;
                    for item in result.items {
                        assert!(selected.insert(item.id));
                    }
                    if let Some(after) = result.next_page {
                        page = after
                    } else {
                        break result.total;
                    }
                };
                assert_eq!(selected.len(), total as usize);
                (selected.len(), total, pages)
            });
        }
    }
}
