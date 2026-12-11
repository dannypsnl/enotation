use super::*;
use crate::parser::{self, complete};
use insta::{assert_debug_snapshot, assert_snapshot};

fn boolean(input: &str) -> Boolean {
    complete(input, parser::boolean).unwrap()
}
fn integer(input: &str) -> Integer {
    complete(input, parser::integer).unwrap()
}
fn rational(input: &str) -> Rational {
    complete(input, parser::rational).unwrap()
}
fn float(input: &str) -> Float {
    complete(input, parser::float).unwrap()
}
fn char(input: &str) -> Char {
    complete(input, parser::char_literal).unwrap()
}
fn identifier(input: &str) -> Identifier {
    complete(input, parser::identifier).unwrap()
}
fn string(input: &str) -> String_ {
    complete(input, parser::string).unwrap()
}
fn literal(input: &str) -> Literal {
    complete(input, parser::literal).unwrap()
}

#[test]
fn parse_boolean() {
    assert_snapshot!(boolean("#t"), @"#t");
    assert_snapshot!(boolean("#f"), @"#f");
}

#[test]
fn parse_integer() {
    assert_snapshot!(integer("123"), @"123");
    assert_snapshot!(integer("-1"), @"-1");
    assert_snapshot!(integer("-10"), @"-10");
    assert_snapshot!(integer("0"), @"0");
    assert_snapshot!(integer("+0"), @"0");
    assert_snapshot!(integer("-0"), @"0");
}

#[test]
fn parse_rational() {
    assert_snapshot!(rational("1/2"), @"1/2");
    assert_snapshot!(rational("-1/10"), @"-1/10");
}

#[test]
fn parse_float() {
    assert_snapshot!(float("1.23"), @"1.23");
}

#[test]
fn parse_char() {
    assert_snapshot!(char("#\\c"), @"#\\c");
    assert_snapshot!(char("#\\tab"), @"#\\tab");
    assert_snapshot!(char("#\\/"), @"#\\/");
}

#[test]
fn parse_identifier() {
    assert_snapshot!(identifier("abc"), @"abc");
    assert_snapshot!(identifier("obscure-name-!$%^&*-_=+<.>/?"), @"obscure-name-!$%^&*-_=+<.>/?");
    assert_snapshot!(identifier("世界"), @"世界");
    assert_snapshot!(identifier("本好きの下剋上"), @"本好きの下剋上");

    assert_snapshot!(identifier("a123"), @"a123");
    assert_snapshot!(identifier("a-123"), @"a-123");
    assert_snapshot!(identifier("syntax-parse"), @"syntax-parse");
    assert_snapshot!(identifier("λ"), @"λ");
    assert_snapshot!(identifier("require"), @"require");
    assert_snapshot!(identifier("😇"), @"😇");

    assert_snapshot!(identifier("#%hello"), @"#%hello");
    assert_snapshot!(identifier("5a"), @"5a");
    assert_snapshot!(identifier("ok#"), @"ok#");
    assert_snapshot!(identifier("|6|"), @"|6|");
    assert_snapshot!(identifier("|one, two|"), @"|one, two|");
}

#[test]
fn invalid_identifier() {
    assert!(complete(".", parser::identifier).is_err());
    assert!(complete("#abc", parser::identifier).is_err());
    assert!(complete("{}", parser::identifier).is_err());
    assert!(complete("`", parser::identifier).is_err());
    assert!(complete(r#""abc""#, parser::identifier).is_err());
    assert!(complete("789", parser::identifier).is_err());
}

#[test]
fn parse_number_or_identifier_by_longest_match() {
    assert_debug_snapshot!(literal("5a"), @r#"
    Identifier(
        Identifier {
            name: "5a",
        },
    )
    "#);
    assert_snapshot!(literal("-"), @"-");
    assert_snapshot!(literal("->"), @"->");
    assert_snapshot!(literal("1."), @"1.");
    assert_snapshot!(literal("1_000"), @"1000");
    assert_snapshot!(literal("1_0/2_0"), @"10/20");
    assert_snapshot!(literal("-.5"), @"-0.5");
    assert!(complete("99999999999999999999", parser::literal).is_err());
}

#[test]
fn parse_string() {
    assert_snapshot!(string(r#""abc""#), @r#""abc""#);
    assert_snapshot!(string(r#""""#), @r#""""#);
    assert_snapshot!(string(r#""hello, world 123!""#), @r#""hello, world 123!""#);
    assert_snapshot!(string(r#""世界 😇""#), @r#""世界 😇""#);
    assert_snapshot!(string(r#""a\"b\\c\nd\te""#), @r#""a\"b\\c\nd\te""#);
    assert_eq!(string(r#""a\"b\\c\nd""#).value, "a\"b\\c\nd");
    assert_eq!(string("\"multi\nline\"").value, "multi\nline");
    assert_eq!(string(r#""'quoted'""#).value, "'quoted'");
    assert_eq!(
        string(r#""(1 2) ; not a comment""#).value,
        "(1 2) ; not a comment"
    );
}

#[test]
fn invalid_string() {
    assert!(complete(r#""abc"#, parser::string).is_err());
    assert!(complete(r#""a\qb""#, parser::string).is_err());
    assert!(complete(r#""abc\""#, parser::string).is_err());
}

#[test]
fn parse_char_by_longest_match() {
    assert_snapshot!(char("#\\("), @r"#\(");
    assert_snapshot!(char("#\\space"), @r"#\space");
    assert!(complete("#\\nope", parser::char_literal).is_err());
}

#[test]
fn parse_literal() {
    assert_snapshot!(literal("#t"), @"#t");
    assert_snapshot!(literal("123"), @"123");
    assert_snapshot!(literal("1/2"), @"1/2");
    assert_snapshot!(literal("1.23"), @"1.23");
    assert_snapshot!(literal("#\\c"), @"#\\c");
    assert_snapshot!(literal("\"abc\""), @"\"abc\"");
    assert_snapshot!(literal("\"a b\""), @"\"a b\"");
}
