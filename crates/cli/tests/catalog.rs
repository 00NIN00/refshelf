use refshelf_core::Library;
use serde_json::{Value, json};
use std::{
    env, fs,
    path::Path,
    process::{Command, Output},
};

fn command(root: &Path, group: &str, action: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_refshelf"))
        .args([group, action])
        .arg(root)
        .args(args)
        .arg("--json")
        .output()
        .unwrap()
}
fn ok(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    serde_json::from_slice(&output.stdout).unwrap()
}
fn error(output: Output, code: &str) {
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stderr).unwrap()["error"]["code"],
        code
    );
}
fn input(area: &Path, name: &str, value: Value) -> String {
    let path = area.join(name);
    fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
    path.to_str().unwrap().into()
}
#[test]
fn catalog_cli_commands_json_text_and_errors() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let lib = Library::init(&root).unwrap();
    // A small virtual card isolates CLI catalog behavior from codec installation.
    rusqlite::Connection::open(root.join("catalog.sqlite")).unwrap().execute_batch("INSERT INTO cards(id,name,media_type,state) VALUES('one','Один','png','available'),('two','Два','gif','available');").unwrap();
    let tag = ok(command(&root, "tag", "create", &[" Café "]));
    let id = tag["id"].as_str().unwrap();
    assert_eq!(
        ok(command(&root, "tag", "create", &["CAFE\u{301}"]))["id"],
        id
    );
    assert_eq!(
        ok(command(&root, "tag", "list", &[]))
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        ok(command(&root, "tag", "rename", &[id, "Избранный тег"]))["id"],
        id
    );
    let collection = ok(command(&root, "collection", "create", &["Набор"]));
    let cid = collection["id"].as_str().unwrap();
    assert_eq!(
        ok(command(
            &root,
            "collection",
            "rename",
            &[cid, "Новый набор"]
        ))["id"],
        cid
    );
    assert_eq!(ok(command(&root, "collection", "list", &[]))[0]["id"], cid);
    let patch = input(
        area.path(),
        "patch.json",
        json!({"add_tags":[id],"add_collections":[cid]}),
    );
    assert_eq!(
        ok(command(&root, "item", "assign", &[&patch, "one"]))["changed_links"],
        2
    );
    ok(command(
        &root,
        "item",
        "edit",
        &["one", "note", "Заметка для поиска"],
    ));
    ok(command(&root, "item", "edit", &["one", "favorite", "true"]));
    let query = input(
        area.path(),
        "query.json",
        json!({"version":1,"text":"ЗАМЕТКА","include":[id],"collection":cid,"favorite":true}),
    );
    let search = || {
        Command::new(env!("CARGO_BIN_EXE_refshelf"))
            .arg("search")
            .arg(&root)
            .arg(&query)
            .arg("--json")
            .output()
            .unwrap()
    };
    assert_eq!(ok(search())["items"][0]["id"], "one");
    let smart = ok(command(&root, "smart", "create", &["Моя умная", &query]));
    let sid = smart["id"].as_str().unwrap();
    assert_eq!(ok(command(&root, "smart", "search", &[sid]))["total"], 1);
    error(
        command(&root, "collection", "delete", &[cid]),
        "dependency_conflict",
    );
    error(
        command(&root, "tag", "delete", &[id]),
        "dependency_conflict",
    );
    error(
        command(
            &root,
            "item",
            "assign",
            &[
                &input(
                    area.path(),
                    "smart-patch.json",
                    json!({"add_collections":[sid]}),
                ),
                "two",
            ],
        ),
        "invalid_assignment",
    );
    let all = input(area.path(), "all.json", json!({"match":"OR"}));
    ok(command(&root, "smart", "update", &[sid, "Все файлы", &all]));
    assert_eq!(
        ok(command(&root, "smart", "list", &[]))[0]["query"]["include"],
        json!([])
    );
    assert_eq!(ok(command(&root, "smart", "search", &[sid]))["total"], 2);
    let text = Command::new(env!("CARGO_BIN_EXE_refshelf"))
        .arg("smart")
        .arg("search")
        .arg(&root)
        .arg(sid)
        .output()
        .unwrap();
    assert!(text.status.success());
    assert!(String::from_utf8(text.stdout).unwrap().contains("Один"));
    ok(command(&root, "tag", "delete", &[id]));
    ok(command(&root, "collection", "delete", &[cid]));
    assert_eq!(lib.item_info("one").unwrap().note, "Заметка для поиска");
    assert!(lib.item_info("one").unwrap().tags.is_empty());
    let bad = input(area.path(), "bad.json", json!({"include":["absent"]}));
    error(
        Command::new(env!("CARGO_BIN_EXE_refshelf"))
            .arg("search")
            .arg(&root)
            .arg(bad)
            .arg("--json")
            .output()
            .unwrap(),
        "invalid_assignment",
    );
    fs::write(&query, b"{\"version\":99}").unwrap();
    error(search(), "invalid_query");
    fs::write(&query, b"{\"typo\":true}").unwrap();
    error(search(), "invalid_query");
    ok(command(&root, "smart", "delete", &[sid]));
    assert_eq!(ok(command(&root, "smart", "list", &[])), json!([]));
}

#[cfg(windows)]
#[test]
fn demo_helper_rejects_junctions_before_reading_or_writing_outside_worktree() {
    for component in [".local", ".local/g2", ".local/g2/linked-demo"] {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().join("worktree");
        let tools = root.join("tools");
        fs::create_dir_all(&tools).unwrap();
        let helper = tools.join("demo-catalog.ps1");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/demo-catalog.ps1"),
            &helper,
        )
        .unwrap();
        let outside = tempfile::tempdir().unwrap();
        let sentinel = outside.path().join("sentinel.txt");
        let demo_json = outside.path().join("demo.json");
        fs::write(&sentinel, b"outside data must stay unchanged").unwrap();
        fs::write(
            &demo_json,
            b"not JSON: the helper must refuse before reading this",
        )
        .unwrap();
        let link = root.join(component.replace('/', "\\"));
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        let junction = Command::new("cmd.exe")
            .args(["/D", "/C", "mklink", "/J"])
            .arg(&link)
            .arg(outside.path())
            .output()
            .unwrap();
        assert!(junction.status.success(), "{junction:?}");
        let mut command = Command::new("powershell.exe");
        command
            .args(["-NoProfile", "-File"])
            .arg(&helper)
            .arg("-PrepareOnly");
        if component.ends_with("linked-demo") {
            command.arg("-DemoPath").arg(&link);
        }
        let output = command.output().unwrap();
        // Remove only the junction itself; inspect its target independently below.
        fs::remove_dir(&link).unwrap();
        assert!(!output.status.success(), "accepted junction at {component}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("Demo path contains a reparse point"),
            "{output:?}"
        );
        assert_eq!(
            fs::read(&sentinel).unwrap(),
            b"outside data must stay unchanged"
        );
        assert_eq!(
            fs::read(&demo_json).unwrap(),
            b"not JSON: the helper must refuse before reading this"
        );
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 2);
    }
}
