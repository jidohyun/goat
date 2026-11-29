use std::path::PathBuf;
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::*;
use crate::pen::PenChannel;

const ID: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbb";
const KEY: &str = "VVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVU";

struct Fixture {
    dir: PathBuf,
}

impl Fixture {
    fn new() -> Fixture {
        let dir = std::env::temp_dir().join(format!("goat2-mesh-dial-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("channel"), "release\n").unwrap();
        Fixture { dir }
    }
    /// A stand-in for goat2-pen: a shell script with this body ($3 node id, $5 key, $7 home, $8 @service).
    fn pen(&self, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt as _;
        let p = self.dir.join(format!("pen-{}", rand::random::<u32>()));
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }
    fn node(&self) -> PenNode {
        PenNode {
            dir: self.dir.clone(),
            channel: PenChannel::Release,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn target() -> ServiceTarget {
    ServiceTarget {
        node_id: ID.into(),
        noise_pub: KEY.into(),
    }
}

#[tokio::test]
async fn a_ready_line_opens_a_two_way_stream_with_the_exact_arguments_and_a_stderr_tail() {
    let f = Fixture::new();
    let args = f.dir.join("args");
    let pen = f.pen(&format!(
        r#"echo "$@" > '{}'; printf 'pen-ready v1 %s %s\nafter\n' "$3" "$5" >&2; exec cat"#,
        args.display()
    ));
    let mut s = open_service(&f.node(), &pen, &target(), "goat2")
        .await
        .unwrap();
    s.write_all(b"ping").await.unwrap();
    s.shutdown().await.unwrap();
    let mut back = String::new();
    s.read_to_string(&mut back).await.unwrap();
    assert_eq!(back, "ping");
    assert!(s.wait().await.unwrap().success());
    assert_eq!(s.stderr_tail(), "after\n");
    assert_eq!(
        std::fs::read_to_string(&args).unwrap().trim(),
        format!(
            "pipe --node {ID} --noise {KEY} --home {} @goat2",
            f.dir.display()
        )
    );
}

#[tokio::test]
async fn every_wrong_start_is_refused_and_leaves_no_child() {
    let f = Fixture::new();
    type Check = fn(&OpenError) -> bool;
    let cases: [(&str, Check); 5] = [
        (
            r#"printf 'pen-ready v1 cccccccccccccccccccccccccc %s\n' "$5" >&2; exec sleep 30"#,
            |e| matches!(e, OpenError::Line),
        ),
        (
            r#"head -c 200 /dev/zero | tr '\0' x >&2; exec sleep 30"#,
            |e| matches!(e, OpenError::Line),
        ),
        (
            r#"printf x; sleep 0.2; printf 'pen-ready v1 %s %s\n' "$3" "$5" >&2; exec sleep 30"#,
            |e| matches!(e, OpenError::Stdout),
        ),
        ("exit 3", |e| matches!(e, OpenError::Exit)),
        ("exec sleep 30", |e| matches!(e, OpenError::Deadline)),
    ];
    for (body, want) in cases {
        let pen = f.pen(&format!("echo $$ > '{}/pid'; {body}", f.dir.display()));
        let start = std::time::Instant::now();
        let e = open_with(
            &f.node(),
            &pen,
            &target(),
            "goat2",
            Duration::from_millis(1500),
        )
        .await
        .err()
        .unwrap();
        assert!(want(&e), "{body}: {e:?}");
        assert!(start.elapsed() < Duration::from_secs(5), "{body}");
        let pid = std::fs::read_to_string(f.dir.join("pid")).unwrap();
        let alive = std::process::Command::new("kill")
            .args(["-0", pid.trim()])
            .status()
            .unwrap()
            .success();
        assert!(!alive, "{body}: the child is still running");
    }
}

#[tokio::test]
async fn a_bad_target_or_the_other_channels_folder_spawns_nothing() {
    let f = Fixture::new();
    let marker = f.dir.join("ran");
    let pen = f.pen(&format!("touch '{}'", marker.display()));
    let bad_id = ServiceTarget {
        node_id: "B".repeat(26),
        ..target()
    };
    let bad_key = ServiceTarget {
        noise_pub: "x".into(),
        ..target()
    };
    assert!(matches!(
        open_service(&f.node(), &pen, &bad_id, "goat2").await,
        Err(OpenError::Invalid(_))
    ));
    assert!(matches!(
        open_service(&f.node(), &pen, &bad_key, "goat2").await,
        Err(OpenError::Invalid(_))
    ));
    assert!(matches!(
        open_service(&f.node(), &pen, &target(), "a.b").await,
        Err(OpenError::Invalid(_))
    ));
    let dev = PenNode {
        channel: PenChannel::Dev,
        ..f.node()
    };
    assert!(matches!(
        open_service(&dev, &pen, &target(), "goat2").await,
        Err(OpenError::Node(_))
    ));
    assert!(!marker.exists());
}
