use crate::{
    Decimal, Delimiter, EFile, ENotation, ENotationBody, Float, QuoteKind, parse_file,
    parse_notation,
};

use insta::*;
use num_bigint::{BigInt, BigUint};

fn notation(input: &str) -> ENotation {
    parse_notation(input).unwrap()
}

fn body(input: &str) -> ENotationBody {
    notation(input).body
}

fn all(input: &str) -> EFile {
    match parse_file(input) {
        Ok(file) => file,
        Err(error) => panic!("{}", error),
    }
}

#[test]
fn parse_boolean() {
    assert_snapshot!(notation("#t"), @"#t");
    assert_snapshot!(notation("#f"), @"#f");
    assert!(matches!(body("#t"), ENotationBody::Boolean(true)));
}

#[test]
fn parse_integer() {
    assert_snapshot!(notation("123"), @"123");
    assert_snapshot!(notation("-1"), @"-1");
    assert_snapshot!(notation("-10"), @"-10");
    assert_snapshot!(notation("0"), @"0");
    assert_snapshot!(notation("+0"), @"0");
    assert_snapshot!(notation("-0"), @"0");
    assert_snapshot!(notation("1_000"), @"1000");
    assert_snapshot!(notation("99999999999999999999"), @"99999999999999999999");
    assert_snapshot!(
        notation("-123_456_789_012_345_678_901_234_567_890"),
        @"-123456789012345678901234567890"
    );
    assert!(
        matches!(body("+18446744073709551616"), ENotationBody::Integer(integer) if integer == BigInt::from(u64::MAX) + 1)
    );
}

#[test]
fn parse_rational() {
    assert_snapshot!(notation("1/2"), @"1/2");
    assert_snapshot!(notation("-1/10"), @"-1/10");
    assert_snapshot!(notation("1_0/2_0"), @"10/20");
    assert_snapshot!(
        notation("-100000000000000000000/300000000000000000000"),
        @"-100000000000000000000/300000000000000000000"
    );
    assert!(matches!(
        body("-3/4"),
        ENotationBody::Rational { numerator, denominator }
            if numerator == BigInt::from(-3) && denominator == BigUint::from(4u8)
    ));
}

#[test]
fn parse_float() {
    assert_snapshot!(notation("1.23"), @"1.23");
    assert_snapshot!(notation("-.5"), @"-0.5");
    assert_snapshot!(notation("1.0"), @"1.0");
    assert_snapshot!(notation("-0.0"), @"-0.0");
    assert_snapshot!(notation("100000000000000000000.0"), @"100000000000000000000.0");
    for source in ["1.0", "-0.0", "0.000001", "100000000000000000000.0", "1.5"] {
        let printed = notation(source).to_string();
        assert!(
            matches!(body(&printed), ENotationBody::Float(_)),
            "`{source}` printed as `{printed}` does not read back as a float"
        );
    }
}

#[test]
fn parse_float_without_losing_precision() {
    assert_snapshot!(notation("0.1000000000000000000001"), @"0.1000000000000000000001");
    assert_snapshot!(notation("1.50"), @"1.50");
    assert_snapshot!(notation("1_000.000_1"), @"1000.0001");
    assert!(matches!(
        body("-12.340"),
        ENotationBody::Float(Float::Finite(Decimal { negative: true, significand, fraction_digits: 3 }))
            if significand == BigUint::from(12340u32)
    ));
    let ENotationBody::Float(tenth) = body("0.1") else {
        panic!("expected float");
    };
    assert_eq!(tenth.to_f64(), 0.1);
}

#[test]
fn parse_special_float() {
    assert_snapshot!(notation("+inf.0"), @"+inf.0");
    assert_snapshot!(notation("-inf.0"), @"-inf.0");
    assert_snapshot!(notation("+nan.0"), @"+nan.0");
    assert_snapshot!(notation("-nan.0"), @"+nan.0");
    assert!(matches!(
        body("-inf.0"),
        ENotationBody::Float(Float::NegativeInfinity)
    ));
    assert!(matches!(body("inf"), ENotationBody::Identifier(_)));
    assert!(matches!(body("+inf"), ENotationBody::Identifier(_)));
}

#[test]
fn float_from_f64_reads_back() {
    for value in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        -0.0,
        1.0,
        0.1,
        1e300,
        1e-300,
    ] {
        let printed = Float::from(value).to_string();
        let ENotationBody::Float(read_back) = body(&printed) else {
            panic!("`{printed}` does not read back as a float");
        };
        let read_back = read_back.to_f64();
        assert!(
            read_back.to_bits() == value.to_bits() || (value.is_nan() && read_back.is_nan()),
            "{value} printed as `{printed}` read back as {read_back}"
        );
    }
}

#[test]
fn parse_character() {
    assert_snapshot!(notation("#\\c"), @r"#\c");
    assert_snapshot!(notation("#\\tab"), @r"#\tab");
    assert_snapshot!(notation("#\\/"), @r"#\/");
    assert_snapshot!(notation("#\\("), @r"#\(");
    assert_snapshot!(notation("#\\space"), @r"#\space");
    assert!(parse_notation("#\\nope").is_err());
}

#[test]
fn parse_identifier() {
    assert_snapshot!(notation("abc"), @"abc");
    assert_snapshot!(notation("obscure-name-!$%^&*-_=+<.>/?"), @"obscure-name-!$%^&*-_=+<.>/?");
    assert_snapshot!(notation("世界"), @"世界");
    assert_snapshot!(notation("本好きの下剋上"), @"本好きの下剋上");
    assert_snapshot!(notation("a123"), @"a123");
    assert_snapshot!(notation("a-123"), @"a-123");
    assert_snapshot!(notation("syntax-parse"), @"syntax-parse");
    assert_snapshot!(notation("λ"), @"λ");
    assert_snapshot!(notation("😇"), @"😇");
    assert_snapshot!(notation("#%hello"), @"#%hello");
    assert_snapshot!(notation("5a"), @"5a");
    assert_snapshot!(notation("ok#"), @"ok#");
    assert_snapshot!(notation("-"), @"-");
    assert_snapshot!(notation("->"), @"->");
    assert_snapshot!(notation("1."), @"1.");
}

#[test]
fn parse_quoted_identifier() {
    assert_snapshot!(notation("|6|"), @"|6|");
    assert_snapshot!(notation("|one, two|"), @"|one, two|");
    assert_snapshot!(notation("|abc|"), @"abc");
    assert_snapshot!(notation("|+inf.0|"), @"|+inf.0|");
    assert!(matches!(body("|6|"), ENotationBody::Identifier(name) if name == "6"));
}

#[test]
fn invalid_identifier() {
    assert!(parse_notation(".").is_err());
    assert!(parse_notation(".abc").is_err());
    assert!(parse_notation("#abc").is_err());
    assert!(parse_notation("`").is_err());
    assert!(matches!(body("789"), ENotationBody::Integer(integer) if integer == BigInt::from(789)));
    assert!(matches!(body("5a"), ENotationBody::Identifier(name) if name == "5a"));
}

#[test]
fn parse_string() {
    assert_snapshot!(notation(r#""abc""#), @r#""abc""#);
    assert_snapshot!(notation(r#""""#), @r#""""#);
    assert_snapshot!(notation(r#""hello, world 123!""#), @r#""hello, world 123!""#);
    assert_snapshot!(notation(r#""世界 😇""#), @r#""世界 😇""#);
    assert_snapshot!(notation(r#""a\"b\\c\nd\te""#), @r#""a\"b\\c\nd\te""#);
    assert!(
        matches!(body(r#""a\"b\\c\nd""#), ENotationBody::String(value) if value == "a\"b\\c\nd")
    );
    assert!(
        matches!(body("\"multi\nline\""), ENotationBody::String(value) if value == "multi\nline")
    );
    assert!(matches!(body(r#""'quoted'""#), ENotationBody::String(value) if value == "'quoted'"));
}

#[test]
fn invalid_string() {
    assert!(parse_notation(r#""abc"#).is_err());
    assert!(parse_notation(r#""a\qb""#).is_err());
    assert!(parse_notation(r#""abc\""#).is_err());
}

#[test]
fn parse_list() {
    assert_snapshot!(notation("(1 2 3)"), @"(1 2 3)");
    assert_snapshot!(notation("[1 2 3]"), @"[1 2 3]");
    assert_snapshot!(notation("(1 (2 3))"), @"(1 (2 3))");
    assert_snapshot!(notation("[1 [2 3]]"), @"[1 [2 3]]");
    assert_snapshot!(notation("(1 [2 3])"), @"(1 [2 3])");
    assert_snapshot!(notation("()"), @"()");
    assert!(matches!(
        body("[1]"),
        ENotationBody::List {
            delimiter: Delimiter::Bracket,
            ..
        }
    ));
    assert!(parse_notation("(1 2]").is_err());
}

#[test]
fn parse_vector() {
    assert_snapshot!(notation("#(1 2 3)"), @"#(1 2 3)");
    assert_snapshot!(notation("#[1 2 3]"), @"#[1 2 3]");
    assert_snapshot!(notation("#(1 #(2 3))"), @"#(1 #(2 3))");
}

#[test]
fn parse_set() {
    assert_snapshot!(notation("#{1 2 3}"), @"#{1 2 3}");
    assert_snapshot!(notation("#{1 #{2 3}}"), @"#{1 #{2 3}}");
}

#[test]
fn parse_object() {
    assert_snapshot!(notation("{}"), @"{}");
    assert_snapshot!(notation("{a : 1}"), @"{a : 1}");
    assert_snapshot!(notation("{a : 1, b : 2, c : 3}"), @"{a : 1, b : 2, c : 3}");
    assert_snapshot!(notation("{a : 1, b : 2,}"), @"{a : 1, b : 2}");
    assert_snapshot!(notation("{a : 1, b : {c : 2, d : 3}}"), @"{a : 1, b : {c : 2, d : 3}}");
    assert_snapshot!(notation("{|x y| : 1}"), @"{|x y| : 1}");
    assert!(parse_notation("{1 : 2}").is_err());
}

#[test]
fn parse_quoting() {
    assert_snapshot!(notation("'(1 2 3)"), @"'(1 2 3)");
    assert_snapshot!(notation("'1"), @"'1");
    assert_snapshot!(notation("''1"), @"''1");
    assert_snapshot!(notation("`(1 2 3)"), @"`(1 2 3)");
    assert_snapshot!(notation("`(1 2 ,a)"), @"`(1 2 ,a)");
    assert_snapshot!(notation("`(1 ,@b)"), @"`(1 ,@b)");
    assert!(matches!(
        body(",@b"),
        ENotationBody::Quoted {
            kind: QuoteKind::UnquoteSplicing,
            ..
        }
    ));
}

#[test]
fn parse_syntaxing() {
    assert_snapshot!(notation("#'(1 2 3)"), @"#'(1 2 3)");
    assert_snapshot!(notation("#'1"), @"#'1");
    assert_snapshot!(notation("#'#'1"), @"#'#'1");
    assert_snapshot!(notation("#`(1 2 3)"), @"#`(1 2 3)");
    assert_snapshot!(notation("#`1"), @"#`1");
    assert_snapshot!(notation("#`(1 2 #,a)"), @"#`(1 2 #,a)");
    assert_snapshot!(notation("#`(1 2 #,@l 3)"), @"#`(1 2 #,@l 3)");
    assert!(matches!(
        body("#,@l"),
        ENotationBody::Quoted {
            kind: QuoteKind::UnsyntaxSplicing,
            ..
        }
    ));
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
fn span_tracks_line_and_column() {
    let source = "\n  (a\n   \"b\")";
    let file = all(source);
    let span = file.notations[0].span;
    assert_eq!(
        (span.start_line, span.start_column, span.start_offset),
        (2, 3, 3)
    );
    assert_eq!((span.end_line, span.end_column), (3, 8));
    assert_eq!(span.byte_range(), 3..13);
    assert_eq!(span.source_text(source), "(a\n   \"b\")");
}

#[test]
fn nested_span_source_text_uses_byte_offsets() {
    let source = "(世界 [λ \"😇\"])";
    let ENotationBody::List { elements, .. } = body(source) else {
        panic!("expected list");
    };
    let ENotationBody::List {
        elements: inner, ..
    } = &elements[1].body
    else {
        panic!("expected inner list");
    };
    assert_eq!(elements[0].span.source_text(source), "世界");
    assert_eq!(elements[1].span.source_text(source), "[λ \"😇\"]");
    assert_eq!(inner[1].span.source_text(source), "\"😇\"");
    assert_eq!(inner[1].span.start_column, 8);
}

#[test]
fn report_error_position() {
    let error = parse_file("(1 2\n  \"oops").unwrap_err();
    assert_eq!((error.line, error.column), (2, 8));
    assert!(parse_file("(1 2").is_err());
    assert!(parse_file(")").is_err());
}
