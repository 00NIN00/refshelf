#![cfg(any(windows, target_os = "linux"))]

use serde_json::json;
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
};

#[test]
fn one_thumbnail_worker_accepts_more_than_one_bounded_request() {
    let area = tempfile::tempdir().unwrap();
    let path = area.path().join("thumb.gif");
    std::fs::write(
        &path,
        b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff\x21\xf9\x04\x01\x00\x00\x00\x00\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x01\x44\x00\x3b",
    )
    .unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_refshelf"))
        .args(["exchange-native", "thumbnail-worker"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = child.stdout.take().unwrap();

    for size in [128, 42, 256] {
        writeln!(input, "{}", json!({"path": path, "size": size})).unwrap();
        input.flush().unwrap();
        let mut length = [0; 4];
        output.read_exact(&mut length).unwrap();
        let length = u32::from_be_bytes(length) as usize;
        assert!(length <= 1_153_433);
        if size == 42 {
            assert_eq!(length, 0);
        } else {
            assert!(length >= 33);
            let mut png = vec![0; length];
            output.read_exact(&mut png).unwrap();
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        }
    }

    drop(input);
    assert!(child.wait().unwrap().success());
}
