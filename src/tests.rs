use crate::{EFile, ENotation, parse_file, parse_notation};

use insta::*;

fn notation(input: &str) -> ENotation {
    parse_notation(input).unwrap()
}
fn all(input: &str) -> EFile {
    match parse_file(input) {
        Ok(f) => f,
        Err(err) => panic!("{}", err),
    }
}

#[test]
fn parse_random_notation_should_work() {
    assert_snapshot!(notation("1"), @"1");
    assert_snapshot!(notation("#f"), @"#f");
    assert_snapshot!(notation("abc"), @"abc");
    assert_snapshot!(notation("#\\c"), @r"#\c");
    assert_snapshot!(notation("(1 (2 3))"), @"(1 (2 3))");
    assert_snapshot!(notation("({})"), @"({})");
}

#[test]
fn parse_all() {
    assert_snapshot!(all("
    ; a list
    (1 2 3)
    "), @"(1 2 3)");
    assert_snapshot!(all("
    (define x : i32 1)

    (: f : int -> int)
    (define (f x)
      (add1 x))
    "),
          @r"
    (define x : i32 1)
    (: f : int -> int)
    (define (f x) (add1 x))
    ");
}

#[test]
fn parse_comment() {
    assert_snapshot!(all("; this is a comment"), @"");
    assert_snapshot!(all("#;1"), @"");
    assert_snapshot!(all("#;(1 2 3) 4"), @"4");
    assert_snapshot!(all("(1 #; 2 3)"), @"(1 3)");
}

#[test]
fn parse_strings_in_notation() {
    assert_snapshot!(notation(r#"(display "hello, world!\n")"#), @r#"(display "hello, world!\n")"#);
    assert_snapshot!(all(r#"(f ";" "a)") ; done"#), @r#"(f ";" "a)")"#);
}

#[test]
fn parse_unquote_splicing() {
    assert_debug_snapshot!(matches!(
        notation(",@b").body,
        crate::ENotationBody::Quoting(crate::quoting::Quoting::UnquoteSplicing(_))
    ), @"true");
}

#[test]
fn span_tracks_line_and_column() {
    let file = all("\n  (a\n   \"b\")");
    let span = &file.notations[0].span;
    assert_eq!(
        (span.start_line, span.start_col, span.start_offset),
        (2, 3, 3)
    );
    assert_eq!((span.end_line, span.end_col), (3, 8));
    assert_eq!(span.span, "(a\n   \"b\")");
}

#[test]
fn report_error_position() {
    let err = parse_file("(1 2\n  \"oops").unwrap_err();
    assert_eq!((err.line, err.col), (2, 8));
    assert!(parse_file("(1 2").is_err());
    assert!(parse_file(")").is_err());
}
