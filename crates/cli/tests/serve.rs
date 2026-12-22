use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

const BIN: &str = env!("CARGO_BIN_EXE_refshelf");

fn cli(args: &[&str]) -> Value {
    let output = Command::new(BIN).args(args).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

struct Session {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    changes: Vec<i64>,
    progress: Vec<Value>,
}

impl Session {
    fn start(root: &Path) -> Self {
        let mut child = Command::new(BIN)
            .arg("serve")
            .arg(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
            changes: Vec::new(),
            progress: Vec::new(),
        }
    }

    fn request(&mut self, id: &str, method: &str, params: Value) -> Value {
        writeln!(
            &mut self.input,
            "{}",
            json!({"id": id, "method":method, "params":params})
        )
        .unwrap();
        self.input.flush().unwrap();
        loop {
            let mut line = String::new();
            assert!(
                self.output.read_line(&mut line).unwrap() > 0,
                "missing response to {method}"
            );
            let value: Value = serde_json::from_str(&line).unwrap();
            if value["event"] == "import.progress" || value["event"] == "source.progress" {
                self.progress.push(value);
            } else if value["event"] == "catalog.changed" {
                self.changes
                    .push(value["data"]["catalog_revision"].as_i64().unwrap());
            } else {
                assert_eq!(value["id"], id);
                return value;
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn serves_correlated_frames_and_reports_external_revision() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    cli(&["library", "init", root.to_str().unwrap(), "--json"]);
    let mut session = Session::start(&root);
    assert_eq!(
        session.request("hello", "protocol.info", json!({}))["result"],
        json!({"version":1})
    );
    let before = session.request("start", "library.info", json!({}))["result"]["catalog_revision"]
        .as_i64()
        .unwrap();
    assert_eq!(
        session.request("bad", "shell.exec", json!({}))["error"]["code"],
        "method_not_found"
    );
    assert_eq!(
        session.request(
            "bad-arg",
            "item.preview",
            json!({"id":"fake","path":"C:/arbitrary.gif"})
        )["error"]["code"],
        "invalid_params"
    );

    let tag = cli(&[
        "tag",
        "create",
        root.to_str().unwrap(),
        "CLI created",
        "--json",
    ]);
    let after = session.request("poll", "library.info", json!({}))["result"]["catalog_revision"]
        .as_i64()
        .unwrap();
    assert!(after > before);
    let list = session.request("list", "tag.list", json!({}));
    assert_eq!(list["result"][0]["id"], tag["id"]);
    assert_eq!(session.changes, [after]);
    assert_eq!(
        session.request("search", "catalog.search", json!({}))["result"]["catalog_revision"],
        after
    );
}

#[cfg(windows)]
#[test]
fn cli_tag_change_preserves_gui_memberships_and_invalidates_page() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let r = root.to_str().unwrap();
    cli(&["library", "init", r, "--json"]);
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets");
    let mut session = Session::start(&root);
    let report = session.request(
        "import",
        "item.import",
        json!({"sources":[
            {"path": assets.join("orbit.gif")}, {"path": assets.join("pulse.gif")}
        ]}),
    );
    assert_eq!(report["result"]["added"].as_array().unwrap().len(), 2);
    let id = report["result"]["added"][0]["id"].as_str().unwrap();
    let tag = session.request("t", "tag.create", json!({"name":"Initial tag"}));
    let tag_id = tag["result"]["id"].as_str().unwrap();
    let collection = session.request("c", "collection.create", json!({"name":"GUI favourites"}));
    let collection_id = collection["result"]["id"].as_str().unwrap();
    let assign = session.request(
        "assign",
        "item.assign",
        json!({
            "ids":[id], "patch":{"add_tags":[tag_id],"add_collections":[collection_id]}
        }),
    );
    assert_eq!(assign["result"]["affected"], 2);
    let first = session.request("first", "catalog.search", json!({"page":{"limit":1}}));
    let next = first["result"]["next_page"].clone();
    assert!(!next.is_null());

    cli(&["tag", "rename", r, tag_id, "CLI renamed", "--json"]);
    assert!(
        session
            .request("stale", "catalog.search", json!({"page":next}))
            .get("error")
            .is_some()
    );
    let card = session.request("card", "item.info", json!({"id":id}));
    assert_eq!(card["result"]["tags"], json!([tag_id]));
    assert_eq!(card["result"]["collections"], json!([collection_id]));
    let preview = session.request("preview", "item.preview", json!({"id":id}));
    let resolved = Path::new(preview["result"]["path"].as_str().unwrap());
    assert!(resolved.starts_with(root.join("media").canonicalize().unwrap()));
    assert_eq!(preview["result"]["media_type"], "gif");
    assert!(session.changes.len() >= 2);
}

#[test]
fn sorts_and_selects_globally_without_changing_cli_order() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let r = root.to_str().unwrap();
    cli(&["library", "init", r, "--json"]);
    let db = rusqlite::Connection::open(root.join("catalog.sqlite")).unwrap();
    db.execute_batch(
        "INSERT INTO cards(id,name,byte_size,media_type,created_at,state)
         VALUES ('a','Zulu',10,'gif','2024-01-03','available'),
                ('b','Apple',30,'jpeg','2024-01-01','available'),
                ('c','Banana',20,'mp4','2024-01-04','available'),
                ('d','Banana',20,'png','2024-01-02','available'),
                ('e','Banana',20,'png','2024-01-02','available');
         INSERT INTO notifications(id,card_id,kind,path)
         VALUES ('notice','b','rediscovered','fixture.jpg');",
    )
    .unwrap();
    drop(db);
    let query_file = area.path().join("query.json");
    std::fs::write(&query_file, "{}").unwrap();
    let legacy = cli(&["search", r, query_file.to_str().unwrap(), "--json"]);
    let ids = |items: &Value| {
        items
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&legacy["items"]), ["a", "b", "c", "d", "e"]);
    let mut session = Session::start(&root);
    for (sort, expected) in [
        ("newest", ["c", "a", "d", "e", "b"]),
        ("oldest", ["b", "d", "e", "a", "c"]),
        ("name", ["b", "c", "d", "e", "a"]),
        ("name-desc", ["a", "c", "d", "e", "b"]),
        ("size", ["b", "c", "d", "e", "a"]),
        ("type", ["a", "b", "d", "e", "c"]),
    ] {
        let mut page = json!({"limit":2});
        let mut all = Vec::new();
        loop {
            let frame = session.request("sort", "catalog.search", json!({"page":page,"sort":sort}));
            let result = &frame["result"];
            assert_eq!(result["total"], 5, "{frame:?}");
            all.extend(ids(&result["items"]));
            page = result["next_page"].clone();
            if page.is_null() {
                break;
            }
        }
        assert_eq!(all, expected, "sort {sort}");
    }
    let intent = session.request(
        "smart",
        "smart.create",
        json!({"name":"Apple only","query":{"text":"apple"}}),
    );
    let smart_id = intent["result"]["id"].as_str().unwrap();
    let smart = session.request(
        "smart-ids",
        "smart.selection",
        json!({"id":smart_id,"sort":"name"}),
    );
    assert_eq!(
        smart["result"]["items"],
        json!([{"id":"b","tags":[],"collections":[]}])
    );
    let selection = session.request(
        "select",
        "catalog.selection",
        json!({"page":{"limit":2},"sort":"newest"}),
    );
    assert_eq!(ids(&selection["result"]["items"]), ["c", "a"]);
    let wrong = session.request(
        "wrong",
        "catalog.selection",
        json!({"page":selection["result"]["next_page"],"sort":"oldest"}),
    );
    assert_eq!(wrong["error"]["code"], "invalid_query");
    let second = session.request(
        "second",
        "catalog.selection",
        json!({"page":selection["result"]["next_page"],"sort":"newest"}),
    );
    assert_eq!(ids(&second["result"]["items"]), ["d", "e"]);
    let notices = session.request("notices", "notification.list", json!({}));
    assert_eq!(notices["result"][0]["unread"], true);
    assert_eq!(notices["result"][0]["card_id"], "b");
    let noted = session.request("ack", "notification.read", json!({"id":"notice"}));
    assert_eq!(noted["result"]["read"], "notice");
    let stale = session.request(
        "stale",
        "catalog.selection",
        json!({"page":second["result"]["next_page"],"sort":"newest"}),
    );
    assert_eq!(stale["error"]["code"], "stale_page");
    assert_eq!(
        session.request("read", "notification.list", json!({}))["result"][0]["unread"],
        false
    );
}

#[cfg(windows)]
#[test]
fn previews_owned_jpeg_png_and_browser_video() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    cli(&["library", "init", root.to_str().unwrap(), "--json"]);
    let png = area.path().join("pixel.png");
    // Authored one-pixel uncompressed RGBA PNG, no external dependency.
    std::fs::write(
        &png,
        [
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 16, 73, 68, 65, 84, 120, 1, 1, 5, 0, 250,
            255, 0, 255, 0, 0, 255, 5, 0, 1, 255, 250, 92, 136, 209, 0, 0, 0, 0, 73, 69, 78, 68,
            174, 66, 96, 130,
        ],
    )
    .unwrap();
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets");
    let mut session = Session::start(&root);
    let imports = session.request(
        "images",
        "item.import",
        json!({"sources":[
            {"path": assets.join("photo-1441974231531-c6227db76b6e.jpg")},
            {"path": png}
        ]}),
    );
    assert_eq!(
        imports["result"]["added"].as_array().unwrap().len(),
        2,
        "{imports:?}"
    );
    for entry in imports["result"]["added"].as_array().unwrap() {
        let preview = session.request("show", "item.preview", json!({"id":entry["id"]}));
        assert_eq!(preview["result"]["media_type"], "image", "{preview:?}");
        assert!(Path::new(preview["result"]["path"].as_str().unwrap()).is_file());
    }
    // SQLite fixture represents an already validated import. An MP4 import
    // itself can require a configured external decoder, outside this test.
    let video = root.join("media").join("fixture.mp4");
    std::fs::copy(assets.join("flower.mp4"), &video).unwrap();
    let db = rusqlite::Connection::open(root.join("catalog.sqlite")).unwrap();
    db.execute(
        "INSERT INTO cards(id,name,media_type,state,own_path,byte_size)
         VALUES ('video','fixture.mp4','mp4','available','media/fixture.mp4',?1)",
        [std::fs::metadata(&video).unwrap().len() as i64],
    )
    .unwrap();
    drop(db);
    let preview = session.request("video", "item.preview", json!({"id":"video"}));
    assert_eq!(preview["result"]["media_type"], "video", "{preview:?}");
}

#[test]
fn signed_tag_predicates_preserve_legacy_search_and_saved_filters() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let r = root.to_str().unwrap();
    cli(&["library", "init", r, "--json"]);
    let db = rusqlite::Connection::open(root.join("catalog.sqlite")).unwrap();
    db.execute_batch(
        "INSERT INTO tags VALUES ('a','School','school'),('b','One','one');
         INSERT INTO manual_collections VALUES ('picked','Picked');
         INSERT INTO cards(id,name,media_type,state) VALUES
            ('both','Test Both','png','available'),
            ('just-a','Test A','png','available'),
            ('just-b','Other B','mp4','available'),
            ('neither','Test Neither','png','available');
         INSERT INTO card_tags VALUES ('both','a'),('both','b'),('just-a','a'),('just-b','b');
         INSERT INTO collection_cards VALUES ('picked','both'),('picked','just-a'),('picked','just-b');",
    )
    .unwrap();
    drop(db);
    let mut session = Session::start(&root);
    let ids = |response: &Value| {
        response["result"]["items"]
            .as_array()
            .unwrap_or_else(|| panic!("missing result items in {response}"))
            .iter()
            .map(|item| item["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let legacy = json!({"include":["a"],"exclude":["b"],"match":"OR"});
    let signed = json!({"include":["a"],"exclude":["b"],"match":"OR","tag_logic":"signed"});
    for (query, expected) in [
        (legacy.clone(), vec!["just-a"]),
        (signed.clone(), vec!["both", "just-a", "neither"]),
        (
            json!({"include":["a"],"exclude":["b"],"match":"AND","tag_logic":"signed"}),
            vec!["just-a"],
        ),
        (
            json!({"exclude":["a","b"],"match":"OR","tag_logic":"signed"}),
            vec!["just-a", "just-b", "neither"],
        ),
        (
            json!({"exclude":["a","b"],"match":"AND","tag_logic":"signed"}),
            vec!["neither"],
        ),
        (
            json!({"match":"OR","tag_logic":"signed"}),
            vec!["both", "just-a", "just-b", "neither"],
        ),
        (
            json!({"match":"AND","tag_logic":"signed"}),
            vec!["both", "just-a", "just-b", "neither"],
        ),
        (
            json!({"include":["a","b"],"match":"OR","tag_logic":"signed"}),
            vec!["both", "just-a", "just-b"],
        ),
        (
            json!({"include":["a"],"exclude":["b"],"match":"OR","tag_logic":"signed",
                "text":"test","types":["image"],"collection":"picked"}),
            vec!["both", "just-a"],
        ),
    ] {
        let response = session.request("filter", "catalog.search", json!({"query":query}));
        assert_eq!(ids(&response), expected, "{query}");
    }

    let legacy_smart = session.request(
        "legacy-smart",
        "smart.create",
        json!({"name":"Legacy","query":legacy}),
    );
    let legacy_id = legacy_smart["result"]["id"].as_str().unwrap();
    assert!(legacy_smart["result"]["query"].get("tag_logic").is_none());
    let saved = session.request(
        "signed-smart",
        "smart.create",
        json!({"name":"Signed","query":signed}),
    );
    let saved_id = saved["result"]["id"].as_str().unwrap();
    assert_eq!(saved["result"]["query"]["tag_logic"], "signed");
    drop(session);
    let mut session = Session::start(&root);
    assert_eq!(
        ids(&session.request("old", "smart.search", json!({"id":legacy_id}))),
        ["just-a"]
    );
    let first = session.request(
        "first",
        "smart.selection",
        json!({"id":saved_id,"page":{"limit":1},"sort":"name"}),
    );
    assert_eq!(ids(&first), ["just-a"]);
    let page = first["result"]["next_page"].clone();
    assert_eq!(page["cursor"]["query"]["tag_logic"], "signed");
    assert_eq!(
        ids(&session.request(
            "second",
            "smart.selection",
            json!({"id":saved_id,"page":page,"sort":"name"})
        )),
        ["both"]
    );
    assert_eq!(
        session.request(
            "other-query",
            "catalog.search",
            json!({"query":legacy,"page":page,"sort":"name"})
        )["error"]["code"],
        "invalid_query"
    );
    cli(&["tag", "create", r, "Revision bump", "--json"]);
    assert_eq!(
        session.request(
            "old-page",
            "smart.selection",
            json!({"id":saved_id,"page":page,"sort":"name"})
        )["error"]["code"],
        "stale_page"
    );

    let query_file = area.path().join("query.json");
    std::fs::write(&query_file, serde_json::to_vec(&signed).unwrap()).unwrap();
    let cli_result = cli(&["search", r, query_file.to_str().unwrap(), "--json"]);
    assert_eq!(
        ids(&json!({"result":cli_result})),
        ["both", "just-a", "neither"]
    );
}

#[test]
fn import_rpc_accepts_quick_or_full_video_validation_only() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    cli(&["library", "init", root.to_str().unwrap(), "--json"]);
    let mut session = Session::start(&root);
    for mode in ["quick", "full"] {
        let empty = session.request(
            "empty-import",
            "item.import",
            json!({"sources":[],"video_validation":mode}),
        );
        assert!(
            empty["error"]["message"]
                .as_str()
                .unwrap()
                .contains("approved absolute import paths"),
            "{empty}"
        );
    }
    assert_eq!(
        session.request(
            "unknown-validation",
            "item.import",
            json!({"sources":[],"video_validation":"other"}),
        )["error"]["code"],
        "invalid_params"
    );
}

#[cfg(windows)]
#[test]
fn exchange_leases_verified_originals_and_reports_incomplete_selection() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    cli(&["library", "init", root.to_str().unwrap(), "--json"]);
    let mut session = Session::start(&root);
    let asset = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
    let report = session.request(
        "import-export",
        "item.import",
        json!({"sources":[{"path":asset}]}),
    );
    let id = report["result"]["added"][0]["id"].as_str().unwrap();
    let missing = "unknown";
    let mixed = session.request("mixed", "exchange.resolve", json!({"ids":[id, missing]}));
    assert_eq!(mixed["result"]["files"], json!([]));
    assert!(mixed["result"]["lease"].is_null());
    assert_eq!(mixed["result"]["failed"][0]["id"], missing);

    // All-invalid or incomplete selection never reaches the native clipboard.
    let rejected = session.request(
        "refused",
        "clipboard.copy",
        json!({"ids":[id,missing],"mode":"files"}),
    );
    assert_eq!(rejected["result"]["copied"], json!([]));
    assert_eq!(rejected["result"]["failed"].as_array().unwrap().len(), 2);
    assert_eq!(
        session.request(
            "active-multiple",
            "clipboard.copy",
            json!({"ids":[id,missing],"mode":"active-pixels"}),
        )["error"]["code"],
        "invalid_params"
    );
    let drag = session.request("drag", "exchange.resolve", json!({"ids":[id]}));
    let item = &drag["result"]["files"][0];
    assert_eq!(item["id"], id);
    assert_eq!(item["name"], "orbit.gif");
    assert_eq!(item["media_type"], "gif");
    let path = Path::new(item["path"].as_str().unwrap());
    assert_eq!(std::fs::read(path).unwrap(), std::fs::read(asset).unwrap());
    let writable = || std::fs::OpenOptions::new().write(true).open(path);
    let lease = drag["result"]["lease"].as_str().unwrap();
    assert!(writable().is_err());
    assert_eq!(
        session.request("another", "exchange.resolve", json!({"ids":[id]}))["error"]["code"],
        "busy"
    );
    assert_eq!(
        session.request("wrong", "exchange.release", json!({"lease":"wrong"}))["result"]["released"],
        false
    );
    assert!(writable().is_err());
    assert_eq!(
        session.request("release", "exchange.release", json!({"lease":lease}))["result"]["released"],
        true
    );
    assert!(writable().is_ok());
}

#[test]
fn tail_pages_reverse_every_sort_without_missing_ties_or_reusing_stale_cursors() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let r = root.to_str().unwrap();
    cli(&["library", "init", r, "--json"]);
    let db = rusqlite::Connection::open(root.join("catalog.sqlite")).unwrap();
    db.execute_batch(
        "INSERT INTO cards(id,name,byte_size,media_type,created_at,state)
         VALUES ('a','Zulu',10,'gif','2024-01-03','available'),
                ('b','Apple',30,'jpeg','2024-01-01','available'),
                ('c','Banana',20,'mp4','2024-01-04','available'),
                ('d','Banana',20,'png','2024-01-02','available'),
                ('e','Banana',20,'png','2024-01-02','available'),
                ('f','Blue',28,'gif','2024-01-02','archived');",
    )
    .unwrap();
    drop(db);
    let ids = |response: &Value| {
        response["result"]["items"]
            .as_array()
            .unwrap_or_else(|| panic!("missing result items in {response}"))
            .iter()
            .map(|item| item["id"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let mut session = Session::start(&root);
    let smart = session.request(
        "smart",
        "smart.create",
        json!({"name":"Tail smart","query":{}}),
    );
    let smart_id = smart["result"]["id"].as_str().unwrap();
    let mut stale_cursor = Value::Null;
    for sort in [
        "id",
        "newest",
        "oldest",
        "name",
        "name-desc",
        "size",
        "type",
    ] {
        let first = session.request("forward", "catalog.search", json!({"sort":sort}));
        assert!(first["result"].get("previous_page").is_none());
        let expected = ids(&first);
        let last = session.request(
            "last",
            "catalog.search",
            json!({"sort":sort,"edge":"last","page":{"limit":2,"cursor":null}}),
        );
        assert_eq!(ids(&last), expected[3..]);
        assert_eq!(last["result"]["total"], 5);
        assert!(last["result"]["next_page"].is_null());
        let previous = last["result"]["previous_page"].clone();
        assert_eq!(previous["cursor"]["direction"], "backward");
        let invalid = session.request(
            "edge-and-cursor",
            "catalog.search",
            json!({"sort":sort,"edge":"last","page":previous}),
        );
        assert_eq!(invalid["error"]["code"], "invalid_query");
        let previous_result = session.request(
            "previous",
            "catalog.search",
            json!({"sort":sort,"page":previous}),
        );
        assert_eq!(ids(&previous_result), expected[1..3]);
        assert!(previous_result["result"]["next_page"].is_null());
        let head = session.request(
            "head",
            "catalog.search",
            json!({"sort":sort,"page":previous_result["result"]["previous_page"]}),
        );
        assert_eq!(ids(&head), expected[..1]);
        assert_eq!(head["result"].get("previous_page"), Some(&Value::Null));
        let smart_last = session.request(
            "smart-last",
            "smart.search",
            json!({"id":smart_id,"sort":sort,"edge":"last","page":{"limit":2}}),
        );
        assert_eq!(ids(&smart_last), expected[3..]);
        let smart_previous = session.request(
            "smart-prev",
            "smart.search",
            json!({"id":smart_id,"sort":sort,"page":smart_last["result"]["previous_page"]}),
        );
        assert_eq!(ids(&smart_previous), expected[1..3]);
        let normal_selection =
            session.request("selection", "catalog.selection", json!({"sort":sort}));
        assert_eq!(ids(&normal_selection), expected);
        if sort == "type" {
            stale_cursor = previous;
        }
    }
    let different = session.request(
        "different",
        "catalog.search",
        json!({"query":{"text":"banana"},"sort":"type","page":stale_cursor}),
    );
    assert_eq!(different["error"]["code"], "invalid_query");
    let wrong = session.request(
        "wrong",
        "catalog.search",
        json!({"sort":"name","page":stale_cursor}),
    );
    assert_eq!(wrong["error"]["code"], "invalid_query");
    cli(&["tag", "create", r, "new revision", "--json"]);
    let stale = session.request(
        "stale",
        "catalog.search",
        json!({"sort":"type","page":stale_cursor}),
    );
    assert_eq!(stale["error"]["code"], "stale_page");
}

#[cfg(windows)]
#[test]
fn explicit_tag_delete_requires_current_smart_snapshots_and_preserves_originals() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    cli(&["library", "init", root.to_str().unwrap(), "--json"]);
    let asset = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
    let source = area.path().join("source.gif");
    let original = std::fs::read(asset).unwrap();
    std::fs::write(&source, &original).unwrap();
    let mut session = Session::start(&root);
    let tag = session.request("target", "tag.create", json!({"name":"Remove me"}))["result"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let keep = session.request("keep", "tag.create", json!({"name":"Retain me"}))["result"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let imported = session.request(
        "import",
        "item.import",
        json!({
            "sources":[{"path":source}],"tags":[tag,keep]
        }),
    );
    let card = imported["result"]["added"][0]["id"].as_str().unwrap();
    let preview = session.request("preview", "item.preview", json!({"id":card}));
    let owned = Path::new(preview["result"]["path"].as_str().unwrap());

    // Cover both include/exclude, both match modes, legacy and signed queries,
    // a final predicate, and a collection with no dependency.
    let mut expected = Vec::new();
    for (name, query) in [
        (
            "Legacy all",
            json!({"include":[tag],"exclude":[keep],"match":"AND","types":["image"]}),
        ),
        (
            "Legacy any",
            json!({"include":[keep],"exclude":[tag],"match":"OR"}),
        ),
        (
            "Signed all",
            json!({"include":[keep],"exclude":[tag],"match":"AND","tag_logic":"signed","text":"source"}),
        ),
        (
            "Signed any",
            json!({"include":[tag],"exclude":[keep],"match":"OR","tag_logic":"signed"}),
        ),
        (
            "Final predicate",
            json!({"exclude":[tag],"match":"OR","tag_logic":"signed"}),
        ),
        ("Unrelated", json!({"include":[keep],"favorite":true})),
    ] {
        let created = session.request("make", "smart.create", json!({"name":name,"query":query}));
        assert!(created.get("result").is_some(), "{created:#}");
        expected.push(created["result"].clone());
    }
    let delete = |session: &mut Session, params| session.request("delete", "tag.delete", params);
    assert_eq!(
        delete(&mut session, json!({"id":tag}))["error"]["code"],
        "dependency_conflict"
    );

    // A changed query invalidates the consent even when all dependency IDs match.
    let stale = expected[..5].to_vec();
    let row = &mut expected[2];
    row["query"]["text"] = json!("edited outside the dialog");
    let updated = session.request("edit", "smart.update", row.clone());
    assert_eq!(updated["result"], *row);
    let revision =
        session.request("revision", "library.info", json!({}))["result"]["catalog_revision"]
            .clone();
    assert_eq!(
        delete(&mut session, json!({"id":tag,"update_dependents":stale}))["error"]["code"],
        "dependency_conflict"
    );
    assert_eq!(
        delete(
            &mut session,
            json!({"id":tag,"update_dependents":&expected[..4]})
        )["error"]["code"],
        "dependency_conflict"
    );
    let duplicate = [
        &expected[0],
        &expected[0],
        &expected[1],
        &expected[2],
        &expected[3],
        &expected[4],
    ];
    assert_eq!(
        delete(
            &mut session,
            json!({"id":tag,"update_dependents":duplicate})
        )["error"]["code"],
        "dependency_conflict"
    );
    let live = session.request("unchanged", "smart.list", json!({}));
    for row in &expected {
        assert!(live["result"].as_array().unwrap().contains(row));
    }
    let current = session.request("assigned", "item.info", json!({"id":card}));
    assert!(
        current["result"]["tags"]
            .as_array()
            .unwrap()
            .contains(&json!(tag))
    );
    assert_eq!(
        session.request("revision", "library.info", json!({}))["result"]["catalog_revision"],
        revision
    );

    let confirmed = expected[..5].iter().rev().collect::<Vec<_>>();
    assert_eq!(
        delete(
            &mut session,
            json!({"id":tag,"update_dependents":confirmed})
        )["result"],
        json!({"deleted":tag})
    );
    assert_eq!(
        session.request("revision", "library.info", json!({}))["result"]["catalog_revision"]
            .as_i64(),
        Some(revision.as_i64().unwrap() + 1)
    );
    let live = session.request("rewritten", "smart.list", json!({}));
    for row in &mut expected {
        for rule in ["include", "exclude"] {
            row["query"][rule]
                .as_array_mut()
                .unwrap()
                .retain(|id| id != &json!(tag));
        }
        assert!(live["result"].as_array().unwrap().contains(row), "{live:#}");
    }
    assert_eq!(live["result"].as_array().unwrap().len(), expected.len());
    let last = session.request(
        "empty-query",
        "smart.search",
        json!({"id":expected[4]["id"]}),
    );
    assert_eq!(last["result"]["total"], 1); // No remaining rule; the existing card now matches.
    assert_eq!(
        session.request("assigned", "item.info", json!({"id":card}))["result"]["tags"],
        json!([keep])
    );
    assert_eq!(
        session.request("tags", "tag.list", json!({}))["result"][0]["id"],
        keep
    );
    assert_eq!(std::fs::read(&source).unwrap(), original);
    assert_eq!(std::fs::read(owned).unwrap(), original);
}

#[cfg(windows)]
#[test]
fn import_opt_in_reports_real_request_bound_bytes_without_changing_results() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    cli(&["library", "init", root.to_str().unwrap(), "--json"]);
    let good = area.path().join("synthetic.mp4");
    let retry = area.path().join("duplicate.mp4");
    let missing = area.path().join("missing.mp4");
    let payload: u32 = 256 * 1024;
    let mut media = b"\x00\x00\x00\x14ftypisom\x00\x00\x00\x00mp42".to_vec();
    media.extend_from_slice(&(payload + 8).to_be_bytes());
    media.extend_from_slice(b"mdat");
    media.resize(media.len() + payload as usize, 24);
    std::fs::write(&good, &media).unwrap();
    std::fs::write(&retry, &media).unwrap();
    let mut session = Session::start(&root);
    let response = session.request(
        "import-1",
        "item.import",
        json!({"sources":[{"path": good},{"path":retry},{"path":missing}],"progress":true}),
    );
    let report = &response["result"];
    assert_eq!(report["added"][0]["index"], 0, "{response}");
    assert_eq!(report["duplicate"][0]["index"], 1);
    assert_eq!(report["failed"][0]["index"], 2);
    assert_eq!(report["added"][0]["id"], report["duplicate"][0]["id"]);
    let data: Vec<_> = session
        .progress
        .iter()
        .map(|event| {
            assert_eq!(event["id"], "import-1");
            assert_eq!(event["data"]["total_files"], 3);
            assert!(event["data"].get("path").is_none());
            assert!(event["data"].get("name").is_none());
            &event["data"]
        })
        .collect();
    for index in 0..3 {
        let steps: Vec<_> = data.iter().filter(|d| d["file_index"] == index).collect();
        assert_eq!(steps[0]["phase"], "starting");
        assert_eq!(steps[0]["completed_files"], index);
        assert_eq!(steps.last().unwrap()["phase"], "finished");
        assert_eq!(steps.last().unwrap()["completed_files"], index + 1);
    }
    assert!(
        data.windows(2)
            .all(|pair| pair[0]["file_index"].as_u64() <= pair[1]["file_index"].as_u64())
    );
    assert_eq!(data.last().unwrap()["completed_files"], 3);
    for phase in ["hashing", "copying", "verifying"] {
        let counts: Vec<_> = data
            .iter()
            .filter(|d| d["file_index"] == 0 && d["phase"] == phase)
            .map(|d| {
                assert_eq!(d["bytes_total"], media.len() as u64);
                d["bytes_done"].as_u64().unwrap()
            })
            .collect();
        assert_eq!(counts.first(), Some(&0));
        assert_eq!(counts.last(), Some(&(media.len() as u64)));
        assert!(
            counts
                .iter()
                .any(|&count| count > 0 && count < media.len() as u64),
            "{phase}: {counts:?}"
        );
        assert!(counts.windows(2).all(|pair| pair[0] < pair[1]));
    }
    for phase in ["validating", "saving"] {
        let step = data
            .iter()
            .find(|d| d["file_index"] == 0 && d["phase"] == phase)
            .unwrap();
        assert!(step.get("bytes_done").is_none());
        assert!(step.get("bytes_total").is_none());
    }
    session.progress.clear();
    let legacy = session.request(
        "import-legacy",
        "item.import",
        json!({"sources":[{"path":retry}]}),
    );
    assert_eq!(
        legacy["result"]["duplicate"][0]["id"],
        report["added"][0]["id"]
    );
    assert!(session.progress.is_empty());
}

#[test]
fn bulk_metadata_is_exact_atomic_revision_guarded_and_idempotent() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let r = root.to_str().unwrap();
    cli(&["library", "init", r, "--json"]);
    let db = rusqlite::Connection::open(root.join("catalog.sqlite")).unwrap();
    db.execute_batch(
        "INSERT INTO tags VALUES ('tag','Fixture tag','fixture tag');
         INSERT INTO manual_collections VALUES ('group','Fixture collection');
         INSERT INTO cards(id,name,media_type,state,note,favorite) VALUES
            ('one','First','png','available','other note',0),
            ('two','Second','png','missing','',1),
            ('outside','Outside selection','png','archived','untouched',0);
         INSERT INTO card_tags VALUES ('one','tag');
         INSERT INTO collection_cards VALUES ('group','two');",
    )
    .unwrap();
    drop(db);
    let mut session = Session::start(&root);
    let meta = |session: &mut Session, ids: Value| {
        session.request("read", "item.metadata", json!({"ids":ids}))
    };
    let edit = |session: &mut Session, body| session.request("write", "item.edit_many", body);
    let selected = json!(["one", "one", "two"]);
    let first = meta(&mut session, selected.clone());
    let revision = first["result"]["catalog_revision"]
        .as_i64()
        .unwrap_or_else(|| panic!("{first}"));
    assert_eq!(
        first["result"],
        json!({"total":2,"favorite_count":1,"note":{"kind":"mixed"},"catalog_revision":revision})
    );

    for (body, code) in [
        (json!({"ids":[],"favorite":true}), "invalid_params"),
        (
            json!({"ids":["one","unknown"],"favorite":true}),
            "item_not_found",
        ),
        (
            json!({"ids":["one",""],"favorite":true}),
            "invalid_assignment",
        ),
        (
            json!({"ids":["one","a".repeat(129)],"favorite":true}),
            "invalid_assignment",
        ),
        (
            json!({"ids":["one","two"],"note":"invalid\u{0000}"}),
            "invalid_name",
        ),
        (
            json!({"ids":["one","two"],"note":"both","favorite":true}),
            "invalid_params",
        ),
        (json!({"ids":["one","two"]}), "invalid_params"),
    ] {
        let reply = edit(&mut session, body);
        assert_eq!(reply["error"]["code"], code, "{reply:#}");
    }
    assert_eq!(
        meta(&mut session, selected.clone())["result"],
        first["result"]
    );
    assert_eq!(
        edit(
            &mut session,
            json!({"ids":selected,"favorite":true,"expected_revision":revision})
        )["result"],
        json!({"affected":1})
    );
    let second = meta(&mut session, selected.clone())["result"].clone();
    assert_eq!(second["favorite_count"], 2);
    assert_eq!(second["catalog_revision"], revision + 1);
    assert_eq!(
        edit(
            &mut session,
            json!({"ids":selected,"note":"must not overwrite","expected_revision":revision})
        )["error"]["code"],
        "stale_page"
    );
    assert_eq!(meta(&mut session, selected.clone())["result"], second);
    assert_eq!(
        edit(
            &mut session,
            json!({"ids":selected,"favorite":true,"expected_revision":revision+1})
        )["result"],
        json!({"affected":0})
    );
    assert_eq!(meta(&mut session, selected.clone())["result"], second);

    let note = "Общая заметка\nВторая строка";
    assert_eq!(
        cli(&[
            "item",
            "edit-many",
            r,
            "note",
            note,
            "--expected-revision",
            &(revision + 1).to_string(),
            "one",
            "two",
            "--json"
        ]),
        json!({"affected":2})
    );
    let third = meta(&mut session, selected.clone())["result"].clone();
    assert_eq!(
        third,
        json!({"total":2,"favorite_count":2,"note":{"kind":"common","value":note},"catalog_revision":revision+2})
    );
    assert_eq!(cli(&["item", "metadata", r, "one", "two", "--json"]), third);
    assert_eq!(
        edit(
            &mut session,
            json!({"ids":selected,"note":"","expected_revision":revision+2})
        )["result"],
        json!({"affected":2})
    );
    let cleared = meta(&mut session, selected.clone())["result"].clone();
    assert_eq!(cleared["note"], json!({"kind":"common","value":""}));
    assert_eq!(cleared["catalog_revision"], revision + 3);
    assert_eq!(
        edit(
            &mut session,
            json!({"ids":selected,"note":"","expected_revision":revision+3})
        )["result"],
        json!({"affected":0})
    );
    assert_eq!(meta(&mut session, selected)["result"], cleared);
    assert_eq!(
        session.request("links", "item.info", json!({"id":"one"}))["result"]["tags"],
        json!(["tag"])
    );
    assert_eq!(
        session.request("links", "item.info", json!({"id":"two"}))["result"]["collections"],
        json!(["group"])
    );
    assert_eq!(
        meta(&mut session, json!(["outside"]))["result"]["note"]["value"],
        "untouched"
    );
    assert_eq!(session.changes, [revision + 1, revision + 2, revision + 3]);
}

#[cfg(windows)]
#[test]
fn connected_source_rpc_status_progress_and_disconnect_preserve_originals() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let source = area.path().join("source");
    let offline = area.path().join("offline");
    std::fs::create_dir(&source).unwrap();
    let original = source.join("fixture.gif");
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
    let bytes = std::fs::read(fixture).unwrap();
    std::fs::write(&original, &bytes).unwrap();
    let video_bytes = b"\x00\x00\x00\x14ftypisom\x00\x00\x00\x00mp42\x00\x00\x00\x09mdat\x00";
    std::fs::write(source.join("quick.mp4"), video_bytes).unwrap();
    cli(&["library", "init", root.to_str().unwrap(), "--json"]);
    let mut session = Session::start(&root);
    let list = |s: &mut Session| s.request("list", "source.list", json!({}))["result"].clone();
    assert_eq!(list(&mut session), json!([]));
    assert_eq!(
        session.request("relative", "source.add", json!({"path":"relative"}))["error"]["code"],
        "invalid_params"
    );
    let added = session.request("add", "source.add", json!({"path":source}));
    let row = &added["result"];
    let id = row["id"].as_str().unwrap_or_else(|| panic!("{added}"));
    assert_eq!(row["availability"], "unverified");
    assert_eq!(list(&mut session), json!([row]));
    let scan = session.request("scan", "source.scan", json!({"id":id,"progress":true}));
    assert_eq!(scan["result"]["added"], 2, "{scan}");
    assert_eq!(scan["result"]["scanned"], 2);
    assert_eq!(scan["result"]["failures"], json!([]));
    let events = &session.progress;
    assert_eq!(
        events[0],
        json!({"event":"source.progress","id":"scan","data":{"phase":"discovering","attempted":0,"source_count":1,"source_index":1}})
    );
    assert_eq!(
        events[1],
        json!({"event":"source.progress","id":"scan","data":{"phase":"indexing","attempted":0,"source_count":1,"source_index":1,"source_attempted":0,"source_total":2}})
    );
    assert_eq!(
        events.last().unwrap(),
        &json!({"event":"source.progress","id":"scan","data":{"phase":"indexing","attempted":2,"source_count":1,"source_index":1,"source_attempted":2,"source_total":2}})
    );
    assert_eq!(list(&mut session)[0]["availability"], "online");
    let found = session.request("cards", "catalog.search", json!({}));
    let rows = found["result"]["items"].as_array().unwrap();
    let item = rows
        .iter()
        .find(|row| row["name"] == "fixture.gif")
        .unwrap();
    let card = item["id"].as_str().unwrap();
    assert!(item["own_path"].is_null());
    assert!(rows.iter().any(|row| row["name"] == "quick.mp4"
        && row["media_type"] == "mp4"
        && row["own_path"].is_null()));
    session.request("note", "item.edit", json!({"id":card,"note":"retain note"}));
    std::fs::rename(&source, &offline).unwrap();
    assert_eq!(list(&mut session)[0]["availability"], "online");
    session.progress.clear();
    let report = session.request("offline", "source.scan", json!({"id":id}));
    assert_eq!(report["result"]["failures"][0]["source_id"], id);
    assert!(session.progress.is_empty());
    assert_eq!(list(&mut session)[0]["availability"], "root_offline");
    std::fs::rename(&offline, &source).unwrap();
    assert_eq!(
        session.request("remove", "source.remove", json!({"id":id}))["result"],
        json!({"removed":id})
    );
    assert_eq!(list(&mut session), json!([]));
    let again = session.request("add", "source.add", json!({"path":source}));
    assert_eq!(again["result"]["id"], id);
    assert_eq!(again["result"]["availability"], "unverified");
    session.request("again", "source.scan", json!({}));
    assert!(session.progress.is_empty());

    let empty = area.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    session.request("empty", "source.add", json!({"path":empty}));
    std::fs::write(source.join("broken.gif"), b"GIF89a incomplete").unwrap();
    let both = session.request("both", "source.scan", json!({"progress":true}));
    assert_eq!(both["result"]["failures"].as_array().unwrap().len(), 1);
    let events = &session.progress;
    let attempted = |event: &Value| event["data"]["attempted"].as_u64().unwrap();
    assert!(
        events
            .windows(2)
            .all(|pair| attempted(&pair[0]) <= attempted(&pair[1]))
    );
    assert!(
        events
            .iter()
            .all(|e| e["id"] == "both" && e["data"]["source_count"] == 2)
    );
    assert_eq!(attempted(events.last().unwrap()), 3);
    for source_index in [1, 2] {
        let source_events = events
            .iter()
            .filter(|e| e["data"]["source_index"] == source_index)
            .collect::<Vec<_>>();
        assert_eq!(source_events[0]["data"]["phase"], "discovering");
        assert!(source_events[0]["data"].get("source_total").is_none());
        assert_eq!(source_events[1]["data"]["source_attempted"], 0);
        let last = &source_events.last().unwrap()["data"];
        assert_eq!(last["source_attempted"], last["source_total"]);
    }
    assert!(
        events
            .iter()
            .any(|e| e["data"]["source_total"] == 0 && e["data"]["source_attempted"] == 0)
    );
    let info = session.request("card", "item.info", json!({"id":card}));
    assert_eq!(info["result"]["note"], "retain note");
    assert!(info["result"]["own_path"].is_null());
    assert_eq!(std::fs::read(original).unwrap(), bytes);
    assert_eq!(
        std::fs::read(source.join("quick.mp4")).unwrap(),
        video_bytes
    );
}

#[test]
fn bulk_notification_snapshot_marks_850_without_taking_new_rows_or_history() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    cli(&["library", "init", root.to_str().unwrap(), "--json"]);
    let db = rusqlite::Connection::open(root.join("catalog.sqlite")).unwrap();
    db.execute_batch("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<850)
        INSERT INTO notifications(id,kind,path) SELECT 'notice-'||i,'rediscovered','fixture.gif' FROM n;").unwrap();
    let mut session = Session::start(&root);
    let list =
        |s: &mut Session| s.request("list", "notification.list", json!({}))["result"].clone();
    let first = list(&mut session);
    let ids = first
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].clone())
        .collect::<Vec<_>>();
    assert_eq!(ids.len(), 850);
    db.execute(
        "INSERT INTO notifications(id,kind,path) VALUES('new','source_online','fixture')",
        [],
    )
    .unwrap();
    drop(db);
    let revision =
        session.request("start", "library.info", json!({}))["result"]["catalog_revision"]
            .as_i64()
            .unwrap();
    for affected in [850, 0] {
        assert_eq!(
            session.request("read", "notification.read_all", json!({"ids":ids}))["result"],
            json!({"affected":affected})
        );
    }
    let history = list(&mut session);
    let history = history.as_array().unwrap();
    assert_eq!(history.len(), 851);
    let unread = history
        .iter()
        .filter(|n| n["unread"] == true)
        .collect::<Vec<_>>();
    assert_eq!(unread.len(), 1);
    assert_eq!(unread[0]["id"], "new");
    assert_eq!(session.changes, [revision + 1]);
}

#[cfg(windows)]
#[test]
fn preview_uses_catalog_image_format_when_a_supported_suffix_is_mislabeled() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let source = area.path().join("folder");
    std::fs::create_dir(&source).unwrap();
    let original = source.join("fixture.jpg");
    let png = include_bytes!("../../../apps/desktop/assets/refshelf.png");
    std::fs::write(&original, png).unwrap();
    std::fs::write(source.join("wrong.exe"), png).unwrap();
    std::fs::write(
        source.join("not-an-image.jpg"),
        b"<html>not an image</html>",
    )
    .unwrap();
    cli(&["library", "init", root.to_str().unwrap(), "--json"]);
    let mut session = Session::start(&root);
    let add = session.request("source", "source.add", json!({"path":source}));
    let scan = session.request("scan", "source.scan", json!({"id":add["result"]["id"]}));
    assert_eq!(scan["result"]["added"], 1);
    assert_eq!(scan["result"]["failures"].as_array().unwrap().len(), 1);
    let found = session.request("search", "catalog.search", json!({}));
    let cards = found["result"]["items"].as_array().unwrap();
    assert_eq!(cards.len(), 1);
    let card = &cards[0];
    assert_eq!(card["name"], "fixture.jpg");
    assert_eq!(card["media_type"], "png");
    let result = session.request("preview", "item.preview", json!({"id":card["id"]}));
    assert_eq!(result["result"]["media_type"], "image");
    assert_eq!(result["result"]["format"], "png");
    let resolved = Path::new(result["result"]["path"].as_str().unwrap());
    assert_eq!(resolved, original.canonicalize().unwrap());
    assert_eq!(std::fs::read(resolved).unwrap(), png);
    assert!(
        std::fs::read_dir(root.join("media"))
            .unwrap()
            .next()
            .is_none()
    );
}
