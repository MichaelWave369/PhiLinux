use philinux::{
    pipeline::{direct_argv, execute, execute_buffered, supports, PipelineLimits},
    shell::Shell,
    vfs::Vfs,
};

#[test]
fn browser_transport_uses_same_virtual_transforms_without_backpressure_claims() {
    let mut buffered = Vfs::new();
    buffered
        .write_file("source", b"pear\napple\npear\n", false)
        .unwrap();
    let mut threaded = buffered.clone();
    let mut a = Shell::default();
    let mut b = Shell::default();
    let input = "sort < source | uniq | tee chosen | wc -l; grep -F absent < chosen || echo none";
    let r1 = execute(
        input,
        &mut a,
        &mut threaded,
        PipelineLimits::default(),
        || false,
    )
    .unwrap();
    let r2 = execute_buffered(
        input,
        &mut b,
        &mut buffered,
        PipelineLimits::default(),
        || false,
    )
    .unwrap();
    assert_eq!(r1.terminal, r2.terminal);
    assert_eq!(r2.terminal.stdout, b"2\nnone\n");
    assert_eq!(a, b);
    assert_eq!(threaded.to_bytes().unwrap(), buffered.to_bytes().unwrap());
    assert_eq!(r1.stages.len(), r2.stages.len());
    for (left, right) in r1.stages.iter().zip(&r2.stages) {
        assert_eq!(
            (
                left.command.as_str(),
                left.status,
                left.stdin_bytes,
                left.stdout_bytes,
                left.stderr_bytes,
                left.pipe_bytes
            ),
            (
                right.command.as_str(),
                right.status,
                right.stdin_bytes,
                right.stdout_bytes,
                right.stderr_bytes,
                right.pipe_bytes
            )
        );
        assert_eq!(right.transport, "BOUNDED_SERIAL_BUFFER");
        assert_eq!(right.backpressure_waits, None);
    }
}
#[test]
fn direct_plans_are_literal_and_never_change_execution_mode() {
    assert!(supports("printf '%s' data | wc -c").is_ok());
    assert!(supports("printf '%s' data; python setup").is_err());
    assert!(supports("echo $(id)").is_err());
    assert_eq!(
        direct_argv(r#"cat "with spaces.txt""#, &["cat"]).unwrap(),
        ["cat", "with spaces.txt"]
    );
    for bad in &[
        "cat $PATH",
        "cat *.txt",
        "cat x | wc -c",
        "cat 'x' > y",
        "A=1 cat x",
        "cat a; cat b",
        "curl x",
    ] {
        assert!(direct_argv(bad, &["cat"]).is_err(), "{bad}");
    }
}
