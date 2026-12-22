use crate::{AssignmentPatch, ErrorCode, Library, MatchMode, Page, QuerySpec, db};
use rusqlite::{Connection, params};
use std::{
    fs,
    sync::{Arc, Barrier},
    thread,
};

fn fixture() -> (tempfile::TempDir, Library, Vec<String>, String) {
    let area = tempfile::tempdir().unwrap();
    let lib = Library::init(area.path()).unwrap();
    let tags: Vec<_> = ["Свет", "Тёплый", "Исключить"]
        .iter()
        .map(|name| lib.create_tag(name).unwrap().id)
        .collect();
    let collection = lib.create_collection("Выборка").unwrap().id;
    let tx = Connection::open(area.path().join(db::CATALOG)).unwrap();
    for mask in 0..8 {
        let id = format!("c{mask}");
        let kind = ["png", "gif", "mp4"][mask % 3];
        tx.execute("INSERT INTO cards(id,name,note,favorite,media_type,state) VALUES(?1,?2,?3,?4,?5,'available')",params![id,format!("Карточка {mask}"),if mask%2==0 {"Кофе"} else {""},(mask%2) as i32,kind]).unwrap();
        for (bit, tag) in tags.iter().enumerate() {
            if mask & (1 << bit) != 0 {
                tx.execute("INSERT INTO card_tags VALUES(?1,?2)", params![id, tag])
                    .unwrap();
            }
        }
        if mask < 4 {
            tx.execute(
                "INSERT INTO collection_cards VALUES(?1,?2)",
                params![collection, id],
            )
            .unwrap();
        }
    }
    tx.execute(
        "INSERT INTO cards(id,name,state) VALUES('archive','Hidden','archived')",
        [],
    )
    .unwrap();
    (area, lib, tags, collection)
}
fn ids(lib: &Library, query: &QuerySpec) -> Vec<String> {
    lib.search(query, &Page::default())
        .unwrap()
        .items
        .into_iter()
        .map(|item| item.id)
        .collect()
}

#[test]
fn and_or_not_truth_table_and_other_constraints() {
    let (_area, lib, tags, collection) = fixture();
    let pick = |mask: usize| {
        tags.iter()
            .enumerate()
            .filter(|(bit, _)| mask & (1 << bit) != 0)
            .map(|(_, id)| id.clone())
            .collect()
    };
    for include in 0..8 {
        for exclude in 0..8 {
            if include & exclude != 0 {
                continue;
            }
            for mode in [MatchMode::And, MatchMode::Or] {
                for constrained in [false, true] {
                    let q = QuerySpec {
                        include: pick(include),
                        exclude: pick(exclude),
                        match_mode: mode,
                        types: if constrained {
                            vec!["image".into(), "video".into()]
                        } else {
                            vec![]
                        },
                        favorite: constrained,
                        collection: constrained.then(|| collection.clone()),
                        ..Default::default()
                    };
                    let expected: Vec<_> = (0..8)
                        .filter(|mask| {
                            let positive = include == 0
                                || match mode {
                                    MatchMode::And => mask & include == include,
                                    MatchMode::Or => mask & include != 0,
                                };
                            positive
                                && mask & exclude == 0
                                && (!constrained || (mask % 3 != 1 && mask % 2 == 1 && *mask < 4))
                        })
                        .map(|mask| format!("c{mask}"))
                        .collect();
                    assert_eq!(
                        ids(&lib, &q),
                        expected,
                        "include={include} exclude={exclude} mode={mode:?} constrained={constrained}"
                    );
                }
            }
        }
    }
    for (q, expected) in [
        (
            QuerySpec {
                untagged: true,
                match_mode: MatchMode::Or,
                ..Default::default()
            },
            vec!["c0"],
        ),
        (
            QuerySpec {
                untagged: true,
                include: vec![tags[0].clone()],
                ..Default::default()
            },
            vec![],
        ),
        (
            QuerySpec {
                text: " КОФЕ ".into(),
                ..Default::default()
            },
            vec!["c0", "c2", "c4", "c6"],
        ),
        (
            QuerySpec {
                text: "карточка 3".into(),
                ..Default::default()
            },
            vec!["c3"],
        ),
        (
            QuerySpec {
                text: "СВЕТ".into(),
                ..Default::default()
            },
            vec!["c1", "c3", "c5", "c7"],
        ),
        (
            QuerySpec {
                types: vec!["gif".into()],
                ..Default::default()
            },
            vec!["c1", "c4", "c7"],
        ),
        (
            QuerySpec {
                types: vec!["gif".into(), "video".into()],
                favorite: true,
                text: "карточка".into(),
                ..Default::default()
            },
            vec!["c1", "c5", "c7"],
        ),
    ] {
        assert_eq!(ids(&lib, &q), expected);
    }
}

#[test]
fn unicode_tag_ids_rename_and_bulk_preserve_other_metadata() {
    let (_area, lib, tags, collection) = fixture();
    for (first, second) in [
        (" Café ", "CAFE\u{301}"),
        ("ЁЖ", "ёж"),
        ("ＳＫＹ", "sky"),
        ("Straße", "STRASSE"),
        ("Σ", "ς"),
    ] {
        let a = lib.create_tag(first).unwrap();
        assert_eq!(a.id, lib.create_tag(second).unwrap().id);
    }
    assert_eq!(
        lib.create_tag("  ").unwrap_err().code(),
        ErrorCode::InvalidName
    );
    let other = lib.create_collection("Другой набор").unwrap().id;
    lib.edit_item("c1", Some("Не потерять"), Some(true))
        .unwrap();
    let patch = AssignmentPatch {
        add_tags: vec![tags[1].clone()],
        remove_tags: vec![tags[2].clone()],
        add_collections: vec![other.clone()],
        ..Default::default()
    };
    assert_eq!(
        lib.update_assignments(&["c1".into(), "c4".into()], &patch)
            .unwrap(),
        5
    );
    assert_eq!(
        lib.update_assignments(&["c1".into(), "c4".into()], &patch)
            .unwrap(),
        0
    );
    let first = lib.item_info("c1").unwrap();
    assert_eq!(first.note, "Не потерять");
    assert!(first.favorite);
    assert!(first.tags.contains(&tags[0]) && first.tags.contains(&tags[1]));
    assert!(first.collections.contains(&collection) && first.collections.contains(&other));
    assert_eq!(lib.rename_tag(&tags[0], "Обновлённый").unwrap().id, tags[0]);
    assert!(lib.item_info("c1").unwrap().tags.contains(&tags[0]));
    let before = lib.info().unwrap().catalog_revision;
    assert!(
        lib.update_assignments(
            &["c1".into(), "missing".into()],
            &AssignmentPatch {
                remove_tags: vec![tags[0].clone()],
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(lib.item_info("c1").unwrap().tags.contains(&tags[0]));
    assert_eq!(lib.info().unwrap().catalog_revision, before);
    assert!(lib.rename_tag(&tags[0], "ТЁПЛЫЙ").is_err());
    assert_eq!(
        lib.rename_collection(&other, "Переименован").unwrap().id,
        other
    );
    lib.update_assignments(
        &["c1".into()],
        &AssignmentPatch {
            remove_collections: vec![other.clone()],
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        lib.item_info("c1")
            .unwrap()
            .collections
            .contains(&collection)
    );
    lib.delete_collection(&other).unwrap();
    assert!(lib.item_info("c4").unwrap().collections.is_empty());
}

#[test]
fn smart_snapshot_dynamic_members_and_dependency_deletion() {
    let (_area, lib, tags, collection) = fixture();
    let mut q = QuerySpec {
        include: vec![tags[0].clone()],
        exclude: vec![tags[2].clone()],
        collection: Some(collection.clone()),
        ..Default::default()
    };
    let smart = lib
        .create_smart_collection("Свет без исключённых", &q)
        .unwrap();
    q.include.clear();
    q.exclude.clear();
    q.collection = None;
    lib.search(&q, &Page::default()).unwrap();
    assert_eq!(lib.smart_collections().unwrap()[0].query, smart.query);
    assert_eq!(
        lib.search_smart_collection(&smart.id, &Page::default())
            .unwrap()
            .total,
        2
    );
    lib.update_assignments(
        &["c0".into()],
        &AssignmentPatch {
            add_tags: vec![tags[0].clone()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        lib.search_smart_collection(&smart.id, &Page::default())
            .unwrap()
            .total,
        3
    );
    assert!(
        lib.update_assignments(
            &["c0".into()],
            &AssignmentPatch {
                add_collections: vec![smart.id.clone()],
                ..Default::default()
            }
        )
        .is_err()
    );
    for error in [
        lib.delete_tag(&tags[0]).unwrap_err(),
        lib.delete_tag(&tags[2]).unwrap_err(),
        lib.delete_collection(&collection).unwrap_err(),
    ] {
        assert_eq!(error.code(), ErrorCode::DependencyConflict);
        assert!(error.to_string().contains(&smart.id));
        assert!(error.to_string().contains(&smart.name));
    }
    lib.rename_tag(&tags[0], "Освещение").unwrap();
    assert_eq!(
        lib.search_smart_collection(&smart.id, &Page::default())
            .unwrap()
            .total,
        3
    );
    assert_eq!(
        lib.update_smart_collection(&smart.id, "Все", &q)
            .unwrap()
            .id,
        smart.id
    );
    lib.delete_tag(&tags[0]).unwrap();
    lib.delete_tag(&tags[2]).unwrap();
    lib.delete_collection(&collection).unwrap();
    assert_eq!(
        lib.search_smart_collection(&smart.id, &Page::default())
            .unwrap()
            .total,
        8
    );
    lib.delete_smart_collection(&smart.id).unwrap();
    assert!(lib.smart_collections().unwrap().is_empty());
}

#[test]
fn query_and_pagination_validate_and_never_repeat_cards() {
    let (area, lib, tags, _) = fixture();
    let q = QuerySpec::default();
    let mut page = Page {
        limit: 3,
        ..Default::default()
    };
    let mut all = Vec::new();
    loop {
        let found = lib.search(&q, &page).unwrap();
        assert_eq!(found.total, 8);
        all.extend(found.items.into_iter().map(|item| item.id));
        match found.next_page {
            Some(next) => page = next,
            None => break,
        }
    }
    assert_eq!(all, (0..8).map(|i| format!("c{i}")).collect::<Vec<_>>());
    let next = lib
        .search(
            &q,
            &Page {
                limit: 1,
                ..Default::default()
            },
        )
        .unwrap()
        .next_page
        .unwrap();
    let mut changed = q.clone();
    changed.favorite = true;
    assert_eq!(
        lib.search(&changed, &next).unwrap_err().code(),
        ErrorCode::InvalidQuery
    );
    lib.create_tag("Change").unwrap();
    assert_eq!(
        lib.search(&q, &next).unwrap_err().code(),
        ErrorCode::StalePage
    );
    for bad in [
        QuerySpec {
            version: 2,
            ..Default::default()
        },
        QuerySpec {
            types: vec!["avif".into()],
            ..Default::default()
        },
        QuerySpec {
            include: vec![tags[0].clone()],
            exclude: vec![tags[0].clone()],
            ..Default::default()
        },
    ] {
        assert_eq!(
            lib.search(&bad, &Page::default()).unwrap_err().code(),
            ErrorCode::InvalidQuery
        );
    }
    for bad in [
        QuerySpec {
            include: vec!["unknown".into()],
            ..Default::default()
        },
        QuerySpec {
            collection: Some("unknown".into()),
            ..Default::default()
        },
    ] {
        assert_eq!(
            lib.search(&bad, &Page::default()).unwrap_err().code(),
            ErrorCode::InvalidAssignment
        );
    }
    for limit in [0, 501] {
        assert!(
            lib.search(
                &q,
                &Page {
                    limit,
                    ..Default::default()
                }
            )
            .is_err()
        );
    }
    assert!(serde_json::from_str::<QuerySpec>(r#"{"nested":{}}"#).is_err());
    assert_eq!(
        Library::open_read_only(area.path())
            .unwrap()
            .create_tag("No write")
            .unwrap_err()
            .code(),
        ErrorCode::AccessDenied
    );
}

#[test]
fn concurrent_assignment_commands_keep_each_others_links() {
    let (area, lib, tags, original_collection) = fixture();
    let collections: Vec<_> = (0..2)
        .map(|i| lib.create_collection(&format!("C{i}")).unwrap().id)
        .collect();
    let barrier = Arc::new(Barrier::new(4));
    let mut threads = Vec::new();
    for i in 0..4 {
        let root = area.path().to_owned();
        let barrier = barrier.clone();
        let patch = if i < 2 {
            AssignmentPatch {
                add_tags: vec![tags[i].clone()],
                ..Default::default()
            }
        } else {
            AssignmentPatch {
                add_collections: vec![collections[i - 2].clone()],
                ..Default::default()
            }
        };
        threads.push(thread::spawn(move || {
            let lib = Library::open(&root).unwrap();
            barrier.wait();
            let mut retries = 2;
            loop {
                // Busy is a safe, retryable refusal under contention, not
                // a successful update. All requested links must still land.
                match lib.update_assignments(&["c0".into()], &patch) {
                    Err(error) if error.code() == ErrorCode::Busy && retries > 0 => {
                        retries -= 1;
                        thread::sleep(std::time::Duration::from_millis(20));
                    }
                    result => {
                        result.unwrap();
                        break;
                    }
                }
            }
        }));
    }
    for thread in threads {
        thread.join().unwrap();
    }
    let item = lib.item_info("c0").unwrap();
    assert_eq!(item.tags.len(), 2);
    assert_eq!(item.collections, {
        let mut ids = collections;
        ids.push(original_collection);
        ids.sort();
        ids
    });
    lib.check().unwrap();
}

#[test]
fn v1_v2_migrations_keep_data_and_pre_migration_snapshot() {
    for version in [1, 2, 3, 4, 5] {
        let area = tempfile::tempdir().unwrap();
        let lib =
            Library::init_with_migrations(area.path(), &db::MIGRATIONS[..version - 1]).unwrap();
        let tx = Connection::open(area.path().join(db::CATALOG)).unwrap();
        tx.execute("INSERT INTO cards(id,name,note,favorite,state) VALUES('old','Old','keep',1,'archived')",[]).unwrap();
        if version == 2 {
            tx.execute_batch("INSERT INTO tags VALUES('stable',' CAFÉ ','old-key'); INSERT INTO card_tags VALUES('old','stable'); INSERT INTO manual_collections VALUES('manual','Keep'); INSERT INTO collection_cards VALUES('manual','old');").unwrap();
        }
        drop(tx);
        let opened = Library::open(area.path()).unwrap();
        assert_eq!(opened.info().unwrap().schema_version, 6);
        assert_eq!(opened.info().unwrap().library_id, lib.id);
        assert_eq!(opened.item_info("old").unwrap().note, "keep");
        let snapshot = fs::read_dir(area.path().join("backups"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("pre-migration-")
            })
            .unwrap();
        let backup = Connection::open(snapshot).unwrap();
        assert_eq!(db::version(&backup).unwrap(), version as i64);
        if version == 2 {
            assert_eq!(opened.create_tag("café").unwrap().id, "stable");
            assert_eq!(opened.item_info("old").unwrap().tags, vec!["stable"]);
            assert_eq!(opened.item_info("old").unwrap().collections, vec!["manual"]);
        }
    }
}

#[cfg(windows)]
fn archived_restore(delete_tag: bool) {
    let area = tempfile::tempdir().unwrap();
    let lib = Library::init(area.path()).unwrap();
    let tags: Vec<_> = ["Удалить", "Сохранить"]
        .iter()
        .map(|name| lib.create_tag(name).unwrap().id)
        .collect();
    let collections: Vec<_> = ["Удалить", "Сохранить"]
        .iter()
        .map(|name| lib.create_collection(name).unwrap().id)
        .collect();
    let source =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
    let imported = lib.import(crate::ImportRequest {
        sources: vec![source.clone().into()],
        tags: tags.clone(),
        collections: collections.clone(),
        ..Default::default()
    });
    assert!(imported.failed.is_empty(), "{:?}", imported.failed);
    let first = &imported.added[0];
    lib.edit_item(&first.id, Some("Архивная заметка"), Some(true))
        .unwrap();
    fs::remove_file(area.path().join(&first.own_path)).unwrap();
    let connection = Connection::open(area.path().join(db::CATALOG)).unwrap();
    connection.execute("UPDATE cards SET state='archived',archived_fingerprint=fingerprint,fingerprint=NULL,own_path=NULL WHERE id=?1",[&first.id]).unwrap();
    drop(connection);
    if delete_tag {
        lib.delete_tag(&tags[0]).unwrap();
    } else {
        lib.delete_collection(&collections[0]).unwrap();
    }
    let result = lib.import(crate::ImportRequest {
        sources: vec![source.into()],
        ..Default::default()
    });
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert_eq!(result.promoted[0].id, first.id);
    assert!(result.promoted[0].restored);
    let item = lib.item_info(&first.id).unwrap();
    assert_eq!(item.note, "Архивная заметка");
    assert!(item.favorite);
    assert_eq!(item.tags.len(), if delete_tag { 1 } else { 2 });
    assert!(item.tags.contains(&tags[1]));
    assert_eq!(item.collections.len(), if delete_tag { 2 } else { 1 });
    assert!(item.collections.contains(&collections[1]));
    lib.check().unwrap();
}
#[cfg(windows)]
#[test]
fn archived_item_does_not_restore_deleted_tag() {
    archived_restore(true);
}
#[cfg(windows)]
#[test]
fn archived_item_does_not_restore_deleted_collection() {
    archived_restore(false);
}

#[test]
fn legacy_unicode_collision_rolls_back_without_losing_ids_or_links() {
    let area = tempfile::tempdir().unwrap();
    Library::init_with_migrations(area.path(), &db::MIGRATIONS[..1]).unwrap();
    let db = Connection::open(area.path().join(db::CATALOG)).unwrap();
    db.execute_batch("INSERT INTO tags VALUES('a','Café','first'),('b','CAFÉ','second');")
        .unwrap();
    drop(db);
    let bytes = fs::read(area.path().join(db::CATALOG)).unwrap();
    assert_eq!(
        Library::open(area.path()).unwrap_err().code(),
        ErrorCode::MigrationFailed
    );
    assert_eq!(bytes, fs::read(area.path().join(db::CATALOG)).unwrap());
    let db = Connection::open(area.path().join(db::CATALOG)).unwrap();
    assert_eq!(db::version(&db).unwrap(), 2);
    assert_eq!(
        db.query_row("SELECT count(*) FROM tags", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        2
    );
    assert_eq!(
        fs::read_dir(area.path().join("backups")).unwrap().count(),
        1
    );
}

#[test]
fn changed_cursor_revision_precedes_deleted_tag_and_collection_references() {
    for tag_filter in [true, false] {
        let (_area, lib, tags, collection) = fixture();
        let query = if tag_filter {
            QuerySpec {
                include: vec![tags[0].clone()],
                ..Default::default()
            }
        } else {
            QuerySpec {
                collection: Some(collection.clone()),
                ..Default::default()
            }
        };
        let first = Page {
            limit: 1,
            ..Default::default()
        };
        let next = lib.search(&query, &first).unwrap().next_page.unwrap();
        assert!(lib.search(&query, &next).is_ok());
        lib.edit_item("c0", Some("Revision changed"), None).unwrap();
        assert_eq!(
            lib.search(&query, &next).unwrap_err().code(),
            ErrorCode::StalePage
        );
        let next = lib.search(&query, &first).unwrap().next_page.unwrap();
        if tag_filter {
            lib.delete_tag(&tags[0]).unwrap();
        } else {
            lib.delete_collection(&collection).unwrap();
        }
        assert_eq!(
            lib.search(&query, &next).unwrap_err().code(),
            ErrorCode::StalePage
        );
        assert_eq!(
            lib.search(&query, &first).unwrap_err().code(),
            ErrorCode::InvalidAssignment
        );

        let mut foreign_query = query.clone();
        foreign_query.favorite = true;
        assert_eq!(
            lib.search(&foreign_query, &next).unwrap_err().code(),
            ErrorCode::InvalidQuery
        );
        let other_area = tempfile::tempdir().unwrap();
        let other = Library::init(other_area.path()).unwrap();
        assert_eq!(
            other.search(&query, &next).unwrap_err().code(),
            ErrorCode::InvalidQuery
        );
        let mut malformed = next.clone();
        malformed.cursor.as_mut().unwrap().after.clear();
        assert_eq!(
            lib.search(&query, &malformed).unwrap_err().code(),
            ErrorCode::InvalidQuery
        );
    }
}

#[test]
fn unfiltered_catalog_keeps_order_and_cursor_scope() {
    let (_area, library, _tags, _) = fixture();
    let default = QuerySpec::default();
    let equivalent_signed = QuerySpec {
        text: " \u{3000} ".into(),
        tag_logic: crate::TagLogic::Signed,
        match_mode: MatchMode::Or,
        ..Default::default()
    };
    let page = Page {
        limit: 2,
        ..Default::default()
    };
    for sort in [
        crate::CatalogSort::Id,
        crate::CatalogSort::Newest,
        crate::CatalogSort::Oldest,
        crate::CatalogSort::Name,
        crate::CatalogSort::NameDesc,
        crate::CatalogSort::Size,
        crate::CatalogSort::Type,
    ] {
        let first = library.search_ordered(&default, &page, sort).unwrap();
        let same = library
            .search_ordered(&equivalent_signed, &page, sort)
            .unwrap();
        assert_eq!(first.total, same.total);
        let ids = |items: &[crate::ItemInfo]| {
            items.iter().map(|item| item.id.clone()).collect::<Vec<_>>()
        };
        assert_eq!(ids(&first.items), ids(&same.items));
        let next = first.next_page.unwrap();
        let next_signed = same.next_page.unwrap();
        let more = library.search_ordered(&default, &next, sort).unwrap();
        let signed_more = library
            .search_ordered(&equivalent_signed, &next_signed, sort)
            .unwrap();
        assert_eq!(ids(&more.items), ids(&signed_more.items));
        assert_eq!(
            library
                .search_ordered(&equivalent_signed, &next, sort)
                .unwrap_err()
                .code(),
            ErrorCode::InvalidQuery
        );
    }
}
