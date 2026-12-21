use philinux::shell::{parse, Condition, Shell};

#[test]
fn golden_status_consent_and_quoting() {
    let mut shell = Shell::default();
    let value=shell.execute(r#"X='two words'; printf '%s|%s|%d\n' "$X" '$X' 7; false && echo no || echo $?; printf 'final:%s\n' \\$X"#).expect("valid local script");
    assert_eq!(
        std::str::from_utf8(&value.stdout).unwrap(),
        "two words|$X|7\n1\nfinal:\\two words\n"
    );
    assert_eq!(value.status, 0);
    assert!(!value.clear);
    assert!(shell.execute("clear").unwrap().clear);
}
#[test]
fn assignments_are_private_and_scoped() {
    let mut shell = Shell::default();
    let v = shell
        .execute("A=base; A=temporary env; echo $A; echo '$A'; env")
        .unwrap();
    assert_eq!(
        String::from_utf8(v.stdout).unwrap(),
        "A=temporary\nbase\n$A\nA=base\n"
    );
    assert_eq!(shell.environment().len(), 1);
    assert_eq!(shell.execute("false && true").unwrap().status, 1);
    assert_eq!(shell.execute("printf %q nope").unwrap().status, 2);
}
#[test]
fn invalid_program_is_atomic_and_never_falls_back() {
    let mut shell = Shell::default();
    let before = shell.clone();
    for invalid in [
        "A=never; wget url",
        "A=never; echo $(uname)",
        "A=never; echo `uname`",
        "A=never; echo 'unfinished",
        "A=never; echo > out",
        "A=never; echo *",
        "A=never; echo hi | true",
        "A=never; true &&",
        "A=never; echo 3> file",
        "A=never; echo <(true)",
        "A=never; echo x & true",
    ] {
        assert!(shell.execute(invalid).is_err(), "{invalid}");
        assert_eq!(shell, before);
    }
}
#[test]
fn typed_ast_separates_order_variables_and_redirects() {
    let tree = parse("ENV=work echo \"$ENV\" | printf %s > out && true; false").unwrap();
    assert_eq!(tree.jobs.len(), 3);
    assert_eq!(tree.jobs[0].stages.len(), 2);
    assert_eq!(tree.jobs[0].stages[0].assignments[0].name, "ENV");
    assert_eq!(tree.jobs[0].stages[1].redirects.len(), 1);
    assert_eq!(tree.jobs[1].condition, Condition::OnSuccess);
}
