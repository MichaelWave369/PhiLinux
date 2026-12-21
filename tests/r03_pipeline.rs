use philinux::{
    pipeline::{execute, PipelineLimits},
    shell::Shell,
    vfs::Vfs,
};
use std::sync::atomic::{AtomicUsize, Ordering};

const ROOT: &str = "/home/user/";
fn new_fs() -> Vfs {
    let mut fs = Vfs::new();
    fs.write_file(
        &(ROOT.to_owned() + "seed.txt"),
        b"pear 3\napple 2\npear 3\napricot 5\n",
        false,
    )
    .unwrap();
    fs
}
#[test]
fn pipeline_golden_and_virtual_redirect_overrides() {
    let mut state = Shell::default();
    let mut fs = new_fs();
    let r=execute("TAG=pear; grep -F \"$TAG\" < seed.txt | sort | uniq | awk '{print $2}' | tee number.txt | wc -c > count.txt",
                  &mut state,&mut fs,PipelineLimits{frame_bytes:1,channel_frames:1,..PipelineLimits::default()},||false).unwrap();
    assert_eq!(r.classification, "SIMULATED");
    assert_eq!(r.stages.len(), 6);
    assert!(r.stages.iter().all(|s| s.status == 0));
    assert_eq!(r.stages[0].pipe_bytes, 14);
    assert_eq!(fs.read_file("number.txt").unwrap(), b"3\n");
    assert_eq!(fs.read_file("count.txt").unwrap(), b"2\n");
    execute(
        "echo more >> count.txt; echo pipe | head -n 1 < seed.txt > selected.txt",
        &mut state,
        &mut fs,
        PipelineLimits::default(),
        || false,
    )
    .unwrap();
    assert_eq!(fs.read_file("count.txt").unwrap(), b"2\nmore\n");
    assert_eq!(fs.read_file("selected.txt").unwrap(), b"pear 3\n");
}
#[test]
fn stage_failures_stderr_and_eof() {
    let mut state = Shell::default();
    let mut fs = new_fs();
    let normal = execute(
        "false | grep absent | printf %q 2> errors | wc -c",
        &mut state,
        &mut fs,
        PipelineLimits::default(),
        || false,
    )
    .unwrap();
    assert_eq!(normal.terminal.status, 0);
    assert_eq!(normal.terminal.stdout, b"0\n");
    assert!(normal.terminal.stderr.is_empty());
    assert_eq!(
        normal.stages.iter().map(|s| s.status).collect::<Vec<_>>(),
        vec![1, 1, 2, 0]
    );
    assert!(!fs.read_file("errors").unwrap().is_empty());
    let enforced = execute(
        "false | grep absent | printf %q | wc -c",
        &mut state,
        &mut fs,
        PipelineLimits {
            pipefail: true,
            ..PipelineLimits::default()
        },
        || false,
    )
    .unwrap();
    assert_eq!(enforced.terminal.status, 2);
}
#[test]
fn binary_and_other_declared_subset() {
    let mut state = Shell::default();
    let mut fs = new_fs();
    fs.write_file("binary", b"a\0z\n\xFF\n", false).unwrap();
    let r = execute(
        "head -n 1 < binary | tr az AZ | tail -n 1 > bin",
        &mut state,
        &mut fs,
        PipelineLimits::default(),
        || false,
    )
    .unwrap();
    assert_eq!(r.terminal.status, 0);
    assert_eq!(fs.read_file("bin").unwrap(), b"A\0Z\n");
    let r = execute(
        r#"printf 'name:pear\nname:apple\n' | cut -d : -f 2 | sed 's/pear/plum/g' | sort"#,
        &mut state,
        &mut fs,
        PipelineLimits::default(),
        || false,
    )
    .unwrap();
    assert_eq!(r.terminal.stdout, b"apple\nplum\n");
    let bad = execute(
        "awk 'BEGIN { system(\"whoami\") }' < seed.txt",
        &mut state,
        &mut fs,
        PipelineLimits::default(),
        || false,
    )
    .unwrap();
    assert_eq!(bad.terminal.status, 2);
}
#[test]
fn atomic_refusals_cancellation_and_wildcard_scope() {
    let mut state = Shell::default();
    let mut fs = new_fs();
    fs.write_file("z.txt", b"z", false).unwrap();
    let r = execute(
        "echo *.txt '*.txt'",
        &mut state,
        &mut fs,
        PipelineLimits::default(),
        || false,
    )
    .unwrap();
    assert_eq!(r.terminal.stdout, b"seed.txt z.txt *.txt\n");
    let old = state.clone();
    let snapshot = fs.to_bytes().unwrap();
    for text in [
        "A=yes; echo no > temp; git status",
        "echo no > ../missing/a",
        "echo no > temp; echo more > $(whoami)",
        "echo < /etc/passwd",
        "echo > *.txt",
        "echo 3> never",
        "echo ?.doesnotexist",
    ] {
        assert!(
            execute(text, &mut state, &mut fs, PipelineLimits::default(), || {
                false
            })
            .is_err(),
            "{text}"
        );
        assert_eq!(old, state);
        assert_eq!(snapshot, fs.to_bytes().unwrap());
    }
    assert!(execute(
        "echo toolong | wc -c > never",
        &mut state,
        &mut fs,
        PipelineLimits {
            bytes: 4,
            ..PipelineLimits::default()
        },
        || false
    )
    .is_err());
    assert_eq!(old, state);
    assert_eq!(snapshot, fs.to_bytes().unwrap());
    let calls = AtomicUsize::new(0);
    let r = execute(
        "echo before > never; echo a | wc -c >> never",
        &mut state,
        &mut fs,
        PipelineLimits::default(),
        || calls.fetch_add(1, Ordering::SeqCst) >= 5,
    );
    assert!(r.is_err());
    assert_eq!(old, state);
    assert_eq!(snapshot, fs.to_bytes().unwrap());
}
