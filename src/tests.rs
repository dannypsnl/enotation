use crate::{
    ColumnUnit, DecimalLiteral, Delimiter, ENotation, FloatLiteral, LineIndex, QuoteKind, Spanned,
    Value, parse_notation, parse_notations,
};

use insta::*;
use num_bigint::{BigInt, BigUint};

fn notation(input: &str) -> Spanned<ENotation> {
    parse_notation(input).unwrap()
}

fn unspanned(input: &str) -> ENotation {
    notation(input).value
}

fn all(input: &str) -> String {
    match parse_notations(input) {
        Ok(notations) => notations
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
        Err(error) => panic!("{}", error),
    }
}

fn value(input: &str) -> Value {
    notation(input).to_value().unwrap()
}

#[test]
fn parse_boolean() {
    assert_snapshot!(notation("#t"), @"#t");
    assert_snapshot!(notation("#f"), @"#f");
    assert!(matches!(unspanned("#t"), ENotation::Boolean(true)));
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
        matches!(unspanned("+18446744073709551616"), ENotation::Integer(integer) if integer == BigInt::from(u64::MAX) + 1)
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
        unspanned("-3/4"),
        ENotation::Rational { numerator, denominator }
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
            matches!(unspanned(&printed), ENotation::Float(_)),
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
        unspanned("-12.340"),
        ENotation::Float(FloatLiteral::Finite(DecimalLiteral { negative: true, digits, digits_after_point: 3 }))
            if digits == BigUint::from(12340u32)
    ));
    assert_eq!(value("0.1").to_f64(), Some(0.1));
}

#[test]
fn parse_special_float() {
    assert_snapshot!(notation("+inf.0"), @"+inf.0");
    assert_snapshot!(notation("-inf.0"), @"-inf.0");
    assert_snapshot!(notation("+nan.0"), @"+nan.0");
    assert_snapshot!(notation("-nan.0"), @"+nan.0");
    assert!(matches!(
        unspanned("-inf.0"),
        ENotation::Float(FloatLiteral::NegativeInfinity)
    ));
    assert!(matches!(unspanned("inf"), ENotation::Identifier(_)));
    assert!(matches!(unspanned("+inf"), ENotation::Identifier(_)));
}

#[test]
fn float_from_f64_reads_back() {
    for float in [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        -0.0,
        1.0,
        0.1,
        1e300,
        1e-300,
    ] {
        let printed = Value::from(float).to_string();
        let read_back = value(&printed).to_f64().unwrap();
        assert!(
            read_back == float || (float.is_nan() && read_back.is_nan()),
            "{float} printed as `{printed}` read back as {read_back}"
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
fn parse_unicode_escapes() {
    assert_snapshot!(notation(r"#\u{1F600}"), @"#\\😀");
    assert_snapshot!(notation(r"#\u{41}"), @"#\\A");
    assert_snapshot!(notation(r"#\u"), @"#\\u");
    assert_snapshot!(notation(r"#\u{7}"), @"#\\u{7}");
    assert_snapshot!(notation(r#""a\u{3bb}b\u{1F600}""#), @r#""aλb😀""#);
    assert_snapshot!(notation(r#""bell\u{7}""#), @r#""bell\u{7}""#);
    assert_eq!(value(r#""\u{7f}""#), value("\"\u{7F}\""));
    assert!(matches!(
        unspanned(r"#\u{10FFFF}"),
        ENotation::Character('\u{10FFFF}')
    ));
}

#[test]
fn invalid_unicode_escapes() {
    let error = |source: &str| parse_notation(source).unwrap_err().to_string();
    assert_snapshot!(error(r"#\u{D800}"), @"1:3: U+D800 is not a Unicode scalar value");
    assert_snapshot!(error(r"#\u{110000}"), @"1:3: U+110000 is not a Unicode scalar value");
    assert_snapshot!(error(r"#\u{}"), @"1:3: a Unicode escape is `u{` with 1 to 6 hex digits and `}`");
    assert_snapshot!(error(r"#\u{1234567}"), @"1:3: a Unicode escape is `u{` with 1 to 6 hex digits and `}`");
    assert_snapshot!(error(r#""\u41""#), @"1:3: expected `{` after `u` in a Unicode escape");
    assert_snapshot!(error(r#""\u{41""#), @"1:3: a Unicode escape is `u{` with 1 to 6 hex digits and `}`");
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
    assert_snapshot!(notation("..."), @"...");
    assert_snapshot!(notation(".abc"), @".abc");
    assert_snapshot!(notation(".."), @"..");
}

#[test]
fn parse_quoted_identifier() {
    assert_snapshot!(notation("|6|"), @"|6|");
    assert_snapshot!(notation("|one, two|"), @"|one, two|");
    assert_snapshot!(notation("|abc|"), @"abc");
    assert_snapshot!(notation("|+inf.0|"), @"|+inf.0|");
    assert_snapshot!(notation("|.|"), @"|.|");
    assert!(matches!(unspanned("|6|"), ENotation::Identifier(name) if name == "6"));
}

#[test]
fn invalid_identifier() {
    assert!(parse_notation(".").is_err());
    assert!(parse_notation("(a . b)").is_err());
    assert!(parse_notation("#abc").is_err());
    assert!(parse_notation("`").is_err());
    assert!(parse_notation("a:").is_err());
    assert!(parse_notation("#:a:").is_err());
    assert_snapshot!(notation("a:b"), @"a:b");
    assert_snapshot!(notation("|a:|"), @"|a:|");
    assert_snapshot!(notation(":"), @":");
    assert!(parse_notation("::").is_err());
    assert!(
        matches!(unspanned("789"), ENotation::Integer(integer) if integer == BigInt::from(789))
    );
    assert!(matches!(unspanned("5a"), ENotation::Identifier(name) if name == "5a"));
}

#[test]
fn parse_string() {
    assert_snapshot!(notation(r#""abc""#), @r#""abc""#);
    assert_snapshot!(notation(r#""""#), @r#""""#);
    assert_snapshot!(notation(r#""hello, world 123!""#), @r#""hello, world 123!""#);
    assert_snapshot!(notation(r#""世界 😇""#), @r#""世界 😇""#);
    assert_snapshot!(notation(r#""a\"b\\c\nd\te""#), @r#""a\"b\\c\nd\te""#);
    assert!(
        matches!(unspanned(r#""a\"b\\c\nd""#), ENotation::String(value) if value == "a\"b\\c\nd")
    );
    assert!(
        matches!(unspanned("\"multi\nline\""), ENotation::String(value) if value == "multi\nline")
    );
    assert!(matches!(unspanned(r#""'quoted'""#), ENotation::String(value) if value == "'quoted'"));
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
        unspanned("[1]"),
        ENotation::List {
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
    assert_snapshot!(notation("{a : 1}"), @"{a: 1}");
    assert_snapshot!(notation("{a : 1, b : 2, c : 3}"), @"{a: 1, b: 2, c: 3}");
    assert_snapshot!(notation("{a : 1, b : 2,}"), @"{a: 1, b: 2}");
    assert_snapshot!(notation("{a : 1, b : {c : 2, d : 3}}"), @"{a: 1, b: {c: 2, d: 3}}");
    assert_snapshot!(notation("{|x y| : 1}"), @"{|x y|: 1}");
    assert_snapshot!(notation("{a: 1, b:{c: 2}}"), @"{a: 1, b: {c: 2}}");
    assert_snapshot!(notation("{|a:| : 1}"), @"{|a:|: 1}");
    assert_snapshot!(notation("{|a:|: 1}"), @"{|a:|: 1}");
    assert!(
        matches!(unspanned("{|a:|: 1}"), ENotation::Object { entries } if entries[0].key.value == "a:")
    );
    assert!(parse_notation("{a:: 1}").is_err());
    assert_snapshot!(notation("{:: 1}"), @"{:: 1}");
    assert_snapshot!(notation("{: : 1}"), @"{:: 1}");
    assert!(parse_notation("{: 1}").is_err());
    assert!(parse_notation("{1 : 2}").is_err());
}

#[test]
fn object_errors_name_the_object_position() {
    let message = |source: &str| parse_notation(source).unwrap_err().to_string();
    assert_eq!(
        message("{,k : 1}"),
        "1:2: expected an object key, found `,`"
    );
    assert_eq!(
        message("{a : 1,, b : 2}"),
        "1:8: expected an object key, found `,`"
    );
    assert_eq!(
        message("{1 : 2}"),
        "1:2: object key must be an identifier, found number `1`"
    );
    assert_eq!(
        message("{a 1}"),
        "1:4: expected `:` after object key `a`, found `1`"
    );
    assert_eq!(
        message("{a : }"),
        "1:6: expected a value for object key `a`, found `}`"
    );
    assert_eq!(
        message("{a :"),
        "1:5: expected a value for object key `a`, found end of input"
    );
    assert_eq!(
        message("{a: }"),
        "1:5: expected a value for object key `a`, found `}`"
    );
    assert_eq!(
        message("{a:1}"),
        "1:5: expected `:` after object key `a:1`, found `}`"
    );
    assert_eq!(
        message("{a:: 1}"),
        "1:2: identifier `a:` cannot end with `:`"
    );
    assert_eq!(
        message("{: 1}"),
        "1:4: expected `:` after object key `:`, found `1`"
    );
    assert_eq!(message("a:"), "1:1: label `a:` is allowed only in a list");
}

#[test]
fn nested_values_forget_the_object_context() {
    let message = |source: &str| parse_notation(source).unwrap_err().to_string();
    assert_eq!(message("{a : (b }"), "1:9: unexpected `}`");
    assert_eq!(message("{a : '}"), "1:7: unexpected `}`");
    assert_eq!(
        message("{a : {,b : 1}}"),
        "1:7: expected an object key, found `,`"
    );
    assert_snapshot!(notation("(a : 1, b)"), @"(a : 1 ,b)");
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
        unspanned(",@b"),
        ENotation::Quoted {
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
        unspanned("#,@l"),
        ENotation::Quoted {
            kind: QuoteKind::UnsyntaxSplicing,
            ..
        }
    ));
}

#[test]
fn parse_labels() {
    assert_snapshot!(notation("(window \"main\" size: 10 visible: #t)"), @r#"(window "main" size: 10 visible: #t)"#);
    assert_snapshot!(notation("(point x : 1)"), @"(point x : 1)");
    assert_snapshot!(notation("[f a:(1 2)]"), @"[f a: (1 2)]");
    assert_snapshot!(notation("(size: 1)"), @"(size: 1)");
    assert_snapshot!(notation("(f |x y|: 1 |a:|: 2)"), @"(f |x y|: 1 |a:|: 2)");
    assert_snapshot!(notation("(f |a|:b)"), @"(f a :b)");
    assert_snapshot!(notation("(f a: #;1 2)"), @"(f a: 2)");
    assert_snapshot!(notation("(f a: 1 #;x)"), @"(f a: 1)");
    assert_snapshot!(notation("(:: 1)"), @"(:: 1)");
    assert_snapshot!(notation("(#%a: 1)"), @"(#%a: 1)");
    let ENotation::List {
        elements, entries, ..
    } = unspanned("(f x size: 10)")
    else {
        panic!("expected a list");
    };
    assert_eq!(elements.len(), 2);
    assert_eq!(entries[0].key.value, "size");
    assert_eq!(entries[0].key.span, crate::Span { start: 5, end: 9 });
}

#[test]
fn label_errors_name_the_label() {
    let error = |source: &str| parse_notation(source).unwrap_err().to_string();
    assert_snapshot!(error("(f a: 1 x)"), @"1:9: positional element after named entry `a:`");
    assert_snapshot!(error("(f a: 1 (x))"), @"1:9: positional element after named entry `a:`");
    assert_snapshot!(error("(f a: 1 'x)"), @"1:9: positional element after named entry `a:`");
    assert_snapshot!(error("(f a:)"), @"1:6: expected a value for `a:`, found `)`");
    assert_snapshot!(error("(f a: #;1)"), @"1:10: expected a value for `a:`, found `)`");
    assert_snapshot!(error("(f a:"), @"1:6: expected a value for `a:`, found end of input");
    assert_snapshot!(error("(f a: b: 1)"), @"1:7: expected a value for `a:`, found label `b:`");
    assert_snapshot!(error("#(a: 1)"), @"1:3: label `a:` is allowed only in a list");
    assert_snapshot!(error("#{a: 1}"), @"1:3: label `a:` is allowed only in a list");
    assert_snapshot!(error("{a : b: 1}"), @"1:6: label `b:` is allowed only in a list");
    assert_snapshot!(error("'a:"), @"1:2: label `a:` is allowed only in a list");
    assert_snapshot!(error("|a|:"), @"1:1: label `a:` is allowed only in a list");
    assert_snapshot!(error("(1: 2)"), @"1:2: label `1:` does not name an identifier; write `|1|:`");
    assert_snapshot!(error("(a:: 2)"), @"1:2: label `a::` does not name an identifier; write `|a:|:`");
}

#[test]
fn labels_make_named_entries() {
    assert_eq!(value("(f a: 1 b: 2)"), value("(f b: 2 a: 1)"));
    assert_ne!(value("(f a: 1)"), value("(f a 1)"));
    assert_ne!(value("(a: 1)"), value("{a: 1}"));
    assert_ne!(value("()"), value("{}"));
    assert_snapshot!(value("(f x b: 2 a: 1)").to_string(), @"(f x a: 1 b: 2)");
    assert_snapshot!(value("(a: (b: 1))").to_string(), @"(a: (b: 1))");
    let error = notation("(f a: 1 a: 2)").to_value().unwrap_err();
    assert_eq!(
        error.kind,
        crate::ValueErrorKind::DuplicateKey {
            key: "a".to_string()
        }
    );
    assert_eq!(error.span.byte_range(), 8..9);
}

#[test]
fn parse_tagged() {
    assert_snapshot!(notation("#:myapp/point {x : 1, y : 2}"), @"#:myapp/point {x: 1, y: 2}");
    assert_snapshot!(notation("#:a/b\"s\""), @r#"#:a/b "s""#);
    assert_snapshot!(notation("#:a/b ; note\n #:c/d 1"), @"#:a/b #:c/d 1");
    assert_snapshot!(notation("'#:a/b x"), @"'#:a/b x");
    assert_snapshot!(notation("(1 #;#:a/b x 2)"), @"(1 2)");
    assert_snapshot!(notation("#:a/b #;x y"), @"#:a/b y");
    let ENotation::List { elements, .. } = unspanned("(#:time/instant \"2026\")") else {
        panic!("expected a list");
    };
    let Some(Spanned {
        span,
        value: ENotation::Tagged { tag, notation },
    }) = elements.into_iter().next()
    else {
        panic!("expected a tagged notation");
    };
    assert_eq!(span, crate::Span { start: 1, end: 22 });
    assert_eq!(tag.value, "time/instant");
    assert_eq!(tag.span, crate::Span { start: 3, end: 15 });
    assert!(matches!(notation.into_inner().value, ENotation::String(text) if text == "2026"));
}

#[test]
fn parse_keywords() {
    assert_snapshot!(notation("(struct point (x y) #:[mutable transparent] guard: check)"), @"(struct point (x y) #:[mutable transparent] guard: check)");
    assert_snapshot!(notation("(f flag: #:{t1 t2})"), @"(f flag: #:{t1 t2})");
    assert_snapshot!(notation("(f #:[ a\n |b c| ])"), @"(f #:[a |b c|])");
    assert_snapshot!(notation("(f #:keyword a #:keyword b)"), @"(f #:[a b])");
    assert_snapshot!(notation("#(#:[a] 1)"), @"#(#:[a] 1)");
    assert_snapshot!(notation("#{1 #:[a]}"), @"#{1 #:[a]}");
    assert_snapshot!(notation("(f #;#:[a] x)"), @"(f x)");
    assert_snapshot!(notation("(f #:[a #;b c])"), @"(f #:[a c])");
    assert_snapshot!(notation("(f #:[])"), @"(f)");
    assert_snapshot!(notation("#:{}"), @"#{}");
    assert_snapshot!(notation("#:keyword a"), @"#:keyword a");
    let ENotation::List { elements, .. } = unspanned("(f #:[a b])") else {
        panic!("expected a list");
    };
    assert_eq!(elements.len(), 3);
    let Spanned {
        span,
        value: ENotation::Tagged { tag, notation },
    } = &elements[2]
    else {
        panic!("expected a keyword");
    };
    assert_eq!(*span, crate::Span { start: 8, end: 9 });
    assert_eq!(tag.value, crate::KEYWORD_TAG);
    assert!(matches!(&notation.value, ENotation::Identifier(name) if name == "b"));
}

#[test]
fn keyword_errors() {
    let error = |source: &str| parse_notation(source).unwrap_err().to_string();
    let only_positional =
        "`#:[…]` is allowed only among the positional elements of a list, vector or set";
    assert_eq!(error("#:[a]"), format!("1:1: {only_positional}"));
    assert_eq!(error("{k: #:[a]}"), format!("1:5: {only_positional}"));
    assert_eq!(error("'#:[a]"), format!("1:2: {only_positional}"));
    assert_eq!(error("(f a: #:[a])"), format!("1:7: {only_positional}"));
    assert_snapshot!(error("(f a: 1 #:[m])"), @"1:9: positional element after named entry `a:`");
    assert_snapshot!(error("(f a: 1 #:{m})"), @"1:9: positional element after named entry `a:`");
    assert_snapshot!(error("(f #:[a 1])"), @"1:9: keyword `1` is not an identifier");
    assert_snapshot!(error("#:{a: b}"), @"1:4: keyword `a:` is not an identifier");
    assert_snapshot!(error("(f #:[(a)])"), @"1:7: expected a keyword, found `(`");
    assert_snapshot!(error("(f #:[a"), @"1:8: expected `]` before end of input");
    assert_snapshot!(error("#:{a"), @"1:5: expected `}` before end of input");
}

#[test]
fn keywords_are_reserved_tags() {
    assert_eq!(value("(f #:[a b])"), value("(f #:keyword a #:keyword b)"));
    assert_eq!(value("(f #:[a b])"), value("(f #:[a] #:[b])"));
    assert_ne!(value("(f #:[a b])"), value("(f #:[b a])"));
    assert_ne!(value("(f #:[a])"), value("(f a)"));
    assert_eq!(value("#:{a b}"), value("#{#:keyword a #:keyword b}"));
    assert_eq!(value("#:{b a a}"), value("#:{a b}"));
    assert_eq!(value("(f flag: #:{a})"), value("(f flag: #{#:keyword a})"));
    assert_eq!(value("(f #:[a])").to_string(), "(f #:[a])");
    assert_snapshot!(value("(f #:keyword a #:keyword b x #:[c] k: 1)").to_string(), @"(f #:[a b] x #:[c] k: 1)");
    assert_snapshot!(value("#:{b a}").to_string(), @"#:{a b}");
    assert_snapshot!(value("#{#:keyword a 1}").to_string(), @"#{1 #:[a]}");
    assert_snapshot!(value("{k: #:keyword a}").to_string(), @"{k: #:keyword a}");
    assert_snapshot!(value("(#:keyword 1)").to_string(), @"(#:keyword 1)");
    assert_eq!(
        value("(#:[a])"),
        crate::Value::List {
            elements: vec![crate::Value::keyword("a")].into(),
            entries: Default::default(),
        }
    );
    assert_eq!(value("#:keyword a").keyword_name(), Some("a"));
}

#[test]
fn quotes_are_reserved_tags() {
    for kind in QuoteKind::ALL {
        let sugared = format!("{}x", kind.prefix());
        let tagged = format!("#:{} x", kind.tag_name());
        assert_eq!(value(&sugared), value(&tagged), "`{sugared}`");
        assert_eq!(value(&tagged).to_string(), sugared);
    }
    assert_snapshot!(notation("#:quote x"), @"#:quote x");
    assert_ne!(value("'x"), value("(quote x)"));
}

#[test]
fn invalid_tagged() {
    let error = |source: &str| parse_notation(source).unwrap_err().to_string();
    assert_snapshot!(error("#:point 1"), @"1:3: tag `point` is neither of the form `prefix/name` nor reserved");
    assert_snapshot!(error("#: 1"), @"1:3: expected a tag name after `#:`");
    assert_snapshot!(error("#:/b 1"), @"1:3: tag `/b` is neither of the form `prefix/name` nor reserved");
    assert_snapshot!(error("#:a/ 1"), @"1:3: tag `a/` is neither of the form `prefix/name` nor reserved");
    assert_snapshot!(error("#:1/2 1"), @"1:3: tag `1/2` is neither of the form `prefix/name` nor reserved");
    assert_snapshot!(error("#:mutable"), @"1:3: tag `mutable` is neither of the form `prefix/name` nor reserved");
    assert!(parse_notation("#^a/b 1").is_err());
    assert_snapshot!(error("#:a/b"), @"1:6: unexpected end of input");
    assert_snapshot!(error("(#:a/b)"), @"1:7: unexpected `)`");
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
    assert_snapshot!(all("(#; #; a b c)"), @"(c)");
    assert_snapshot!(all("#; #; a b c"), @"c");
    assert_snapshot!(all("'#;x y"), @"'y");
    assert_snapshot!(all("{a #;b : #;1 2 #;3, #;c d : 4}"), @"{a: 2, d: 4}");
    assert_snapshot!(all("#;(a #;b) [#;[c] d]"), @"[d]");
    assert_eq!(
        parse_notations("{a : #;1}").unwrap_err().to_string(),
        "1:9: expected a value for object key `a`, found `}`"
    );
}

#[test]
fn parse_nesting_deeper_than_the_call_stack_allows_recursion() {
    let depth = 5_000;
    let nest = |open: &str, close: &str| format!("{}1{}", open.repeat(depth), close.repeat(depth));
    for (open, close) in [
        ("(", ")"),
        ("#[", "]"),
        ("{a: ", "}"),
        ("'", ""),
        ("#{", "}"),
    ] {
        let mut notation = &notation(&nest(open, close));
        let mut levels = 0;
        loop {
            notation = match &notation.value {
                ENotation::List { elements, .. }
                | ENotation::Vector { elements, .. }
                | ENotation::Set { elements } => &elements[0],
                ENotation::Object { entries } => &entries[0].value,
                ENotation::Quoted { notation, .. } => notation,
                _ => break,
            };
            levels += 1;
        }
        assert_eq!(levels, depth, "`{open}`");
    }
}

#[test]
fn deep_notations_print_convert_and_encode_without_recursion() {
    let depth = 5_000;
    for (open, close) in [
        ("(", ")"),
        ("#(", ")"),
        ("{a: ", "}"),
        ("'", ""),
        ("#{", "}"),
        ("#:a/b ", ""),
    ] {
        let source = format!("{}1{}", open.repeat(depth), close.repeat(depth));
        let notation = notation(&source);
        assert_eq!(notation.to_string(), source);
        let value = notation.to_value().unwrap();
        assert_eq!(value.to_string(), source);
        let encoding = crate::encode_value(&value);
        assert_eq!(encoding.len(), encode_nesting_overhead(open) * depth + 3);
    }
}

fn encode_nesting_overhead(open: &str) -> usize {
    match open {
        "(" => 3,
        "'" => 7,
        "{a: " => 4,
        "#:a/b " => 5,
        _ => 2,
    }
}

#[test]
fn parse_strings_in_notation() {
    assert_snapshot!(notation(r#"(display "hello, world!\n")"#), @r#"(display "hello, world!\n")"#);
    assert_snapshot!(all(r#"(f ";" "a)") ; done"#), @r#"(f ";" "a)")"#);
}

#[test]
fn span_tracks_line_and_column() {
    let source = "\n  (a\n   \"b\")";
    let span = parse_notations(source).unwrap()[0].span;
    let lines = LineIndex::new(source);
    let start = lines.position(span.start, ColumnUnit::UnicodeScalar);
    let end = lines.position(span.end, ColumnUnit::UnicodeScalar);
    assert_eq!((start.line_index, start.column_index), (1, 2));
    assert_eq!((start.line_number(), start.column_number()), (2, 3));
    assert_eq!((end.line_number(), end.column_number()), (3, 8));
    assert_eq!(span.byte_range(), 3..13);
    assert_eq!(span.source_text(source), "(a\n   \"b\")");
}

#[test]
fn nested_span_source_text_uses_byte_offsets() {
    let source = "(世界 [λ \"😇\"])";
    let ENotation::List { elements, .. } = unspanned(source) else {
        panic!("expected list");
    };
    let ENotation::List {
        elements: inner, ..
    } = &elements[1].value
    else {
        panic!("expected inner list");
    };
    assert_eq!(elements[0].span.source_text(source), "世界");
    assert_eq!(elements[1].span.source_text(source), "[λ \"😇\"]");
    assert_eq!(inner[1].span.source_text(source), "\"😇\"");
    let lines = LineIndex::new(source);
    let columns = |offset, unit| lines.position(offset, unit).column_index;
    let emoji_string = inner[1].span;
    assert_eq!(columns(emoji_string.start, ColumnUnit::Utf8Byte), 12);
    assert_eq!(columns(emoji_string.start, ColumnUnit::Utf16CodeUnit), 7);
    assert_eq!(columns(emoji_string.start, ColumnUnit::UnicodeScalar), 7);
    assert_eq!(columns(emoji_string.end, ColumnUnit::Utf8Byte), 18);
    assert_eq!(columns(emoji_string.end, ColumnUnit::Utf16CodeUnit), 11);
    assert_eq!(columns(emoji_string.end, ColumnUnit::UnicodeScalar), 10);
}

#[test]
fn line_index_follows_lsp_line_endings() {
    let source = "a\r\nb\rc\nd";
    let lines = LineIndex::new(source);
    assert_eq!(lines.line_count(), 4);
    let position = |offset| {
        let position = lines.position(offset, ColumnUnit::Utf8Byte);
        (position.line_index, position.column_index)
    };
    assert_eq!(position(1), (0, 1));
    assert_eq!(position(2), (0, 2));
    assert_eq!(position(3), (1, 0));
    assert_eq!(position(5), (2, 0));
    assert_eq!(position(7), (3, 0));
    assert_eq!(position(source.len()), (3, 1));
}

#[test]
fn line_index_counts_columns_from_the_line_start() {
    let source = "😇\nab";
    let lines = LineIndex::new(source);
    for unit in [
        ColumnUnit::Utf8Byte,
        ColumnUnit::Utf16CodeUnit,
        ColumnUnit::UnicodeScalar,
    ] {
        let position = lines.position(source.find('b').unwrap(), unit);
        assert_eq!((position.line_index, position.column_index), (1, 1));
    }
}

#[test]
fn report_error_position() {
    let error = parse_notations("(1 2\n  \"oops").unwrap_err();
    assert_eq!(error.offset, 12);
    assert_eq!(
        (
            error.character_position.line_number(),
            error.character_position.column_number()
        ),
        (2, 8)
    );
    assert_eq!(error.to_string(), "2:8: unterminated string");
    assert!(parse_notations("(1 2").is_err());
    assert!(parse_notations(")").is_err());
}

mod events {
    use std::io;

    use crate::{
        Container, Delimiter, Event, NotationAlgebra, NotationEvents, NotationStream, QuoteKind,
        Scalar, Span, Spanned, StreamError, parse_notations_with_algebra,
    };

    fn events(source: &str) -> Vec<Event> {
        NotationEvents::new(source.as_bytes())
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn identifier(name: &str, start: usize) -> Event {
        Event::Scalar(Spanned {
            span: Span {
                start,
                end: start + name.len(),
            },
            value: Scalar::Identifier(name.to_string()),
        })
    }

    #[test]
    fn events_follow_the_notation_structure() {
        assert_eq!(
            events("(a #;(b c) 'd) {k : e}"),
            [
                Event::Open {
                    container: Container::List(Delimiter::Parenthesis),
                    start: 0,
                },
                identifier("a", 1),
                Event::Open {
                    container: Container::Quoted(QuoteKind::Quote),
                    start: 11,
                },
                identifier("d", 12),
                Event::Close { end: 13 },
                Event::Close { end: 14 },
                Event::Open {
                    container: Container::Object,
                    start: 15,
                },
                Event::Key(Spanned {
                    span: Span { start: 16, end: 17 },
                    value: "k".to_string(),
                }),
                identifier("e", 20),
                Event::Close { end: 22 },
            ]
        );
    }

    #[test]
    fn tags_open_a_container() {
        assert_eq!(
            events("#:a/b x"),
            [
                Event::Open {
                    container: Container::Tagged(Spanned {
                        span: Span { start: 2, end: 5 },
                        value: "a/b".to_string(),
                    }),
                    start: 0,
                },
                identifier("x", 6),
                Event::Close { end: 7 },
            ]
        );
    }

    #[test]
    fn keywords_desugar_into_keyword_tags() {
        let keyword = |start: usize| Event::Open {
            container: Container::Tagged(Spanned {
                span: Span {
                    start,
                    end: start + 1,
                },
                value: crate::KEYWORD_TAG.to_string(),
            }),
            start,
        };
        assert_eq!(
            events("(#:[a b]) #:{c}"),
            [
                Event::Open {
                    container: Container::List(Delimiter::Parenthesis),
                    start: 0,
                },
                keyword(4),
                identifier("a", 4),
                Event::Close { end: 5 },
                keyword(6),
                identifier("b", 6),
                Event::Close { end: 7 },
                Event::Close { end: 9 },
                Event::Open {
                    container: Container::Set,
                    start: 10,
                },
                keyword(13),
                identifier("c", 13),
                Event::Close { end: 14 },
                Event::Close { end: 15 },
            ]
        );
    }

    #[test]
    fn events_stop_after_an_error() {
        let mut events = NotationEvents::new("(a ]".as_bytes());
        assert!(matches!(events.next(), Some(Ok(Event::Open { .. }))));
        assert!(matches!(events.next(), Some(Ok(Event::Scalar(_)))));
        let error = events.next().unwrap().unwrap_err();
        assert_eq!(error.to_string(), "1:4: unexpected `]`");
        assert!(events.next().is_none());
    }

    #[test]
    fn events_report_read_failures_of_their_source() {
        let characters = "(a b"
            .chars()
            .map(Ok)
            .chain([Err(io::Error::other("lost"))]);
        let results: Vec<_> = NotationEvents::from_characters(characters).collect();
        assert_eq!(results.len(), 4);
        assert!(
            matches!(&results[3], Err(StreamError::Read(error)) if error.to_string() == "lost")
        );
    }

    struct Depth;

    impl NotationAlgebra for Depth {
        type Partial = usize;
        type Output = usize;

        fn open(&mut self, _container: Container, _start: usize) -> usize {
            0
        }

        fn key(&mut self, _partial: &mut usize, _key: Spanned<String>) {}

        fn scalar(&mut self, _scalar: Spanned<Scalar>) -> usize {
            0
        }

        fn give(&mut self, deepest_child: &mut usize, child: usize) {
            *deepest_child = (*deepest_child).max(child);
        }

        fn close(&mut self, deepest_child: usize, _end: usize) -> usize {
            deepest_child + 1
        }
    }

    #[test]
    fn algebras_fold_notations_without_a_tree() {
        assert_eq!(
            parse_notations_with_algebra("x (a [b #;(c (d))] '{k : #{e}}) ()", &mut Depth).unwrap(),
            [0, 4, 1]
        );
        let depths: Vec<usize> = NotationStream::with_algebra("(((x))) y".as_bytes(), Depth)
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(depths, [3, 0]);
    }

    #[test]
    fn events_do_not_build_the_tree() {
        let depth = 1_000_000;
        let source = format!("{}x{}", "(".repeat(depth), ")".repeat(depth));
        let mut deepest = 0usize;
        let mut open = 0usize;
        for event in NotationEvents::new(source.as_bytes()) {
            match event.unwrap() {
                Event::Open { .. } => {
                    open += 1;
                    deepest = deepest.max(open);
                }
                Event::Close { .. } => open -= 1,
                _ => {}
            }
        }
        assert_eq!((deepest, open), (depth, 0));
    }
}

mod streaming {
    use std::cell::Cell;
    use std::collections::VecDeque;
    use std::io::{self, BufRead, Read};
    use std::rc::Rc;

    use crate::{ColumnUnit, ENotation, NotationStream, Spanned, StreamError};

    enum Chunk {
        Bytes(&'static [u8]),
        Failure,
    }

    struct ChunkedReader {
        chunks: VecDeque<Chunk>,
        current: &'static [u8],
        chunks_served: Rc<Cell<usize>>,
    }

    impl ChunkedReader {
        fn new(chunks: Vec<Chunk>) -> (Self, Rc<Cell<usize>>) {
            let chunks_served = Rc::new(Cell::new(0));
            let reader = ChunkedReader {
                chunks: chunks.into(),
                current: &[],
                chunks_served: chunks_served.clone(),
            };
            (reader, chunks_served)
        }
    }

    impl Read for ChunkedReader {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let available = self.fill_buf()?;
            let length = available.len().min(buffer.len());
            buffer[..length].copy_from_slice(&available[..length]);
            self.consume(length);
            Ok(length)
        }
    }

    impl BufRead for ChunkedReader {
        fn fill_buf(&mut self) -> io::Result<&[u8]> {
            if self.current.is_empty() {
                match self.chunks.pop_front() {
                    Some(Chunk::Bytes(bytes)) => {
                        self.chunks_served.set(self.chunks_served.get() + 1);
                        self.current = bytes;
                    }
                    Some(Chunk::Failure) => return Err(io::Error::other("connection lost")),
                    None => {}
                }
            }
            Ok(self.current)
        }

        fn consume(&mut self, amount: usize) {
            self.current = &self.current[amount..];
        }
    }

    fn printed(results: Vec<Result<Spanned<ENotation>, StreamError>>) -> Vec<String> {
        results
            .into_iter()
            .map(|result| match result {
                Ok(notation) => notation.to_string(),
                Err(error) => format!("error: {error}"),
            })
            .collect()
    }

    #[test]
    fn stream_yields_each_notation() {
        let source = "1 (a b) ; comment\n \"s\" #;skipped [x]";
        let results = NotationStream::new(source.as_bytes()).collect();
        assert_eq!(printed(results), ["1", "(a b)", "\"s\"", "[x]"]);
    }

    #[test]
    fn stream_does_not_read_past_a_completed_notation() {
        let (reader, chunks_served) =
            ChunkedReader::new(vec![Chunk::Bytes(b"(a b)"), Chunk::Bytes(b" #{c}")]);
        let mut stream = NotationStream::new(reader);
        assert_eq!(stream.next().unwrap().unwrap().to_string(), "(a b)");
        assert_eq!(chunks_served.get(), 1);
        assert_eq!(stream.next().unwrap().unwrap().to_string(), "#{c}");
        assert_eq!(chunks_served.get(), 2);
        assert!(stream.next().is_none());
    }

    #[test]
    fn stream_decodes_characters_split_across_chunks() {
        let (reader, _) = ChunkedReader::new(vec![
            Chunk::Bytes(b"(\xE4\xB8"),
            Chunk::Bytes(b"\x96\xE7\x95"),
            Chunk::Bytes(b"\x8C \"\xF0\x9F\x98\x87\")"),
        ]);
        let results = NotationStream::new(reader).collect();
        assert_eq!(printed(results), ["(世界 \"😇\")"]);
    }

    #[test]
    fn stream_spans_continue_across_notations() {
        let source = "(a)\n  b";
        let mut stream = NotationStream::new(source.as_bytes());
        let notations: Vec<Spanned<ENotation>> = stream.by_ref().map(Result::unwrap).collect();
        let span = notations[1].span;
        let start = stream
            .line_index()
            .position(span.start, ColumnUnit::Utf16CodeUnit);
        assert_eq!(
            (start.line_index, start.column_index, span.start),
            (1, 2, 6)
        );
        assert_eq!(span.source_text(source), "b");
    }

    #[test]
    fn stream_reports_invalid_utf8_and_stops() {
        let mut stream = NotationStream::new(&b"1 (\xFF)"[..]);
        assert_eq!(stream.next().unwrap().unwrap().to_string(), "1");
        let Some(Err(StreamError::Read(error))) = stream.next() else {
            panic!("expected a read error");
        };
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(stream.next().is_none());
    }

    #[test]
    fn stream_reports_read_failure_and_stops() {
        let (reader, _) = ChunkedReader::new(vec![Chunk::Bytes(b"x (1 "), Chunk::Failure]);
        let results = NotationStream::new(reader).collect();
        assert_eq!(
            printed(results),
            ["x", "error: read error: connection lost"]
        );
    }

    #[test]
    fn stream_parses_any_character_iterator() {
        let pulled = Cell::new(0);
        let characters = "(a) (b c)\n(d"
            .chars()
            .inspect(|_| pulled.set(pulled.get() + 1));
        let mut stream = NotationStream::from_characters(characters.map(Ok));
        assert_eq!(stream.next().unwrap().unwrap().to_string(), "(a)");
        assert_eq!(pulled.get(), 3);
        assert_eq!(stream.next().unwrap().unwrap().to_string(), "(b c)");
        let Some(Err(StreamError::Parse(error))) = stream.next() else {
            panic!("expected a parse error");
        };
        assert_eq!(error.to_string(), "2:3: expected `)` before end of input");
        assert!(stream.next().is_none());
    }

    #[test]
    fn stream_reports_failure_of_a_character_source() {
        let characters = "1 (2"
            .chars()
            .map(Ok)
            .chain([Err(io::Error::other("lost"))]);
        let mut stream = NotationStream::from_characters(characters);
        assert_eq!(stream.next().unwrap().unwrap().to_string(), "1");
        let Some(Err(StreamError::Read(error))) = stream.next() else {
            panic!("expected a read error");
        };
        assert_eq!(error.to_string(), "lost");
        assert!(stream.next().is_none());
    }

    #[test]
    fn stream_reports_parse_error_and_stops() {
        let mut stream = NotationStream::new("ok\n(1 2".as_bytes());
        assert_eq!(stream.next().unwrap().unwrap().to_string(), "ok");
        let Some(Err(StreamError::Parse(error))) = stream.next() else {
            panic!("expected a parse error");
        };
        let position = error.character_position;
        assert_eq!((position.line_number(), position.column_number()), (2, 5));
        assert!(stream.next().is_none());
    }
}

mod binary_encoding {
    use std::io::Cursor;

    use insta::assert_snapshot;

    use crate::{
        BinaryDecodeErrorKind, Spanned, Value, ValueStream, decode_value, decode_values,
        encode_value, encode_values, parse_notations, read_value,
    };

    use super::value;

    fn encode(source: &str) -> Vec<u8> {
        encode_value(&value(source))
    }

    fn values(source: &str) -> Vec<Value> {
        parse_notations(source)
            .unwrap()
            .iter()
            .map(Spanned::to_value)
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn round_trip(source: &str) -> String {
        decode_value(&encode(source)).unwrap().to_string()
    }

    fn decode_error(bytes: &[u8]) -> (usize, BinaryDecodeErrorKind) {
        let error = decode_value(bytes).unwrap_err();
        (error.offset, error.kind)
    }

    #[test]
    fn encodes_exact_bytes() {
        assert_eq!(encode("#f"), [0x00]);
        assert_eq!(encode("#t"), [0x01]);
        assert_eq!(encode("0"), [0x06, 0x01, 0x00]);
        assert_eq!(encode("-1"), [0x06, 0x01, 0xFF]);
        assert_eq!(encode("128"), [0x06, 0x02, 0x00, 0x80]);
        assert_eq!(encode("1/2"), [0x07, 0x01, 0x01, 0x01, 0x02]);
        assert_eq!(encode("1.50"), [0x08, 0x01, 0x01, 0x0F]);
        assert_eq!(encode("-0.5"), [0x08, 0x01, 0x01, 0xFB]);
        assert_eq!(encode("+nan.0"), [0x02]);
        assert_eq!(encode("#\\λ"), [0x05, 0xBB, 0x07]);
        assert_eq!(encode("\"é\""), [0x09, 0x02, 0xC3, 0xA9]);
        assert_eq!(
            encode("(1 a)"),
            [0x0B, 0x02, 0x06, 0x01, 0x01, 0x0A, 0x01, 0x61, 0x00]
        );
        assert_eq!(
            encode("(1 k: 2)"),
            [
                0x0B, 0x01, 0x06, 0x01, 0x01, 0x01, 0x01, 0x6B, 0x06, 0x01, 0x02
            ]
        );
        assert_eq!(encode("()"), [0x0B, 0x00, 0x00]);
        assert_eq!(encode("{}"), [0x0E, 0x00]);
        let mut unsyntax_splicing = vec![0x0F, 0x11];
        unsyntax_splicing.extend_from_slice(b"unsyntax-splicing");
        unsyntax_splicing.extend_from_slice(&[0x0A, 0x01, 0x61]);
        assert_eq!(encode("#,@a"), unsyntax_splicing);
        assert_eq!(
            encode("#:a/b 1"),
            [0x0F, 0x03, 0x61, 0x2F, 0x62, 0x06, 0x01, 0x01]
        );
        assert_eq!(
            encode("{b : #t, a : #f}"),
            [0x0E, 0x02, 0x01, 0x61, 0x00, 0x01, 0x62, 0x01]
        );
    }

    #[test]
    fn equal_values_encode_identically() {
        for (left, right) in [
            ("1.50", "1.5"),
            ("-0.0", "0.0"),
            ("0.000", "0.0"),
            ("10/20", "1/2"),
            ("-4/2", "-2"),
            ("0/7", "0"),
            ("[a [b]]", "(a (b))"),
            ("#[1]", "#(1)"),
            ("|abc|", "abc"),
            ("#{3 1 2 1}", "#{1 2 3}"),
            ("#{1.5 1.50}", "#{1.5}"),
            ("{b : 1, a : 2}", "{a : 2, b : 1}"),
            ("(f b: 1 a: 2)", "(f a: 2 b: 1)"),
            ("'x", "#:quote x"),
            ("-nan.0", "+nan.0"),
        ] {
            assert_eq!(encode(left), encode(right), "`{left}` and `{right}`");
        }
    }

    #[test]
    fn distinct_values_encode_differently() {
        for (left, right) in [
            ("1.0", "1"),
            ("a", "\"a\""),
            ("'x", "(quote x)"),
            ("#(1)", "(1)"),
            ("#{1}", "(1)"),
            ("#\\a", "\"a\""),
            ("()", "{}"),
            ("(a: 1)", "{a: 1}"),
            ("(a 1)", "(a: 1)"),
            ("#:a/b x", "#:a/c x"),
            ("#:a/b x", "'x"),
            ("+inf.0", "-inf.0"),
        ] {
            assert_ne!(encode(left), encode(right), "`{left}` and `{right}`");
        }
    }

    #[test]
    fn decodes_back_to_canonical_text() {
        assert_snapshot!(
            round_trip(r#"(a [b] #[1 2] #{3 1 2} {b : 1, a : 2} 'x #`(#,@y) "s\n" #\space 10/20 1.50 -0.0 +inf.0 |x y| #:p/q [1.50] 123456789012345678901234567890 z: (y: 1) |k l|: 2)"#),
            @r#"(a (b) #(1 2) #{1 2 3} {a: 2, b: 1} 'x #`(#,@y) "s\n" #\space 1/2 1.5 0.0 +inf.0 |x y| #:p/q (1.5) 123456789012345678901234567890 |k l|: 2 z: (y: 1))"#
        );
    }

    #[test]
    fn decoded_values_reencode_identically() {
        let source = r#"(define x {k : #{1/3 "z" #\a}, j : '(1.25 -7)}) #t"#;
        let bytes = encode_values(&values(source));
        let decoded = decode_values(&bytes).unwrap();
        assert_eq!(decoded.len(), 2);
        assert_eq!(encode_values(&decoded), bytes);
    }

    #[test]
    fn values_are_compared_as_values() {
        assert_eq!(value("1.50"), value("1.5"));
        assert_eq!(value("-0.0"), value("0.000"));
        assert_ne!(value("1.5"), value("1.25"));
        assert_eq!(value("1.50"), Value::from(1.5));
        assert_eq!(value("10/20"), value("1/2"));
        assert_eq!(value("-4/2"), value("-2"));
        assert_eq!(value("#{3 1 3}"), value("#{1 3}"));
        assert_eq!(value("[a]"), value("(a)"));
        let float_literal = |source: &str| match super::unspanned(source) {
            crate::ENotation::Float(literal) => literal,
            _ => panic!("expected float"),
        };
        assert_ne!(
            float_literal("1.50"),
            float_literal("1.5"),
            "syntax keeps how the literal was written"
        );
    }

    #[test]
    fn notations_without_a_value_report_where() {
        let source = "(x 1/0)";
        let error = super::notation(source).to_value().unwrap_err();
        assert_eq!(error.kind, crate::ValueErrorKind::ZeroDenominator);
        assert_eq!(error.span.source_text(source), "1/0");

        let source = "{a : 1, b : 2, a : 3}";
        let error = super::notation(source).to_value().unwrap_err();
        assert_eq!(
            error.kind,
            crate::ValueErrorKind::DuplicateKey {
                key: "a".to_string()
            }
        );
        assert_eq!(error.span.byte_range(), 15..16);
        assert_eq!(error.to_string(), "bytes 15..16: duplicate key `a`");
    }

    #[test]
    fn decode_rejects_non_canonical_bytes() {
        use BinaryDecodeErrorKind::*;
        let mut too_deep = [0x0B, 0x01].repeat(200);
        too_deep.push(0x01);
        type ExpectedKind = fn(&BinaryDecodeErrorKind) -> bool;
        let cases: Vec<(&[u8], usize, ExpectedKind)> = vec![
            (&[0xFF], 0, |kind| matches!(kind, UnknownTag(0xFF))),
            (&[0x01, 0x01], 1, |kind| matches!(kind, TrailingBytes)),
            (&[0x09, 0x05, 0x61], 2, |kind| {
                matches!(kind, UnexpectedEndOfInput)
            }),
            (&[0x09, 0x80, 0x00], 1, |kind| {
                matches!(kind, NonMinimalVarint)
            }),
            (
                &[
                    0x09, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x02,
                ],
                1,
                |kind| matches!(kind, VarintOverflow),
            ),
            (&[0x06, 0x00], 1, |kind| matches!(kind, NonMinimalInteger)),
            (&[0x06, 0x02, 0x00, 0x01], 1, |kind| {
                matches!(kind, NonMinimalInteger)
            }),
            (&[0x06, 0x02, 0xFF, 0xFF], 1, |kind| {
                matches!(kind, NonMinimalInteger)
            }),
            (&[0x07, 0x01, 0x01, 0x01, 0x01], 0, |kind| {
                matches!(kind, NonCanonicalRational)
            }),
            (&[0x07, 0x01, 0x02, 0x01, 0x04], 0, |kind| {
                matches!(kind, NonCanonicalRational)
            }),
            (&[0x08, 0x01, 0x01, 0x0A], 0, |kind| {
                matches!(kind, NonCanonicalDecimal)
            }),
            (&[0x08, 0x01, 0x01, 0x00], 0, |kind| {
                matches!(kind, NonCanonicalDecimal)
            }),
            (&[0x05, 0x80, 0xB0, 0x03], 1, |kind| {
                matches!(kind, InvalidCharacter)
            }),
            (&[0x09, 0x01, 0xFF], 2, |kind| matches!(kind, InvalidUtf8)),
            (
                &[0x0D, 0x02, 0x06, 0x01, 0x02, 0x06, 0x01, 0x01],
                5,
                |kind| matches!(kind, UnsortedOrDuplicateSetElements),
            ),
            (
                &[0x0D, 0x02, 0x06, 0x01, 0x01, 0x06, 0x01, 0x01],
                5,
                |kind| matches!(kind, UnsortedOrDuplicateSetElements),
            ),
            (
                &[0x0E, 0x02, 0x01, 0x62, 0x01, 0x01, 0x61, 0x01],
                5,
                |kind| matches!(kind, UnsortedOrDuplicateKeys),
            ),
            (
                &[0x0B, 0x00, 0x02, 0x01, 0x62, 0x01, 0x01, 0x61, 0x01],
                6,
                |kind| matches!(kind, UnsortedOrDuplicateKeys),
            ),
            (&[0x0B, 0x01, 0x01], 3, |kind| {
                matches!(kind, UnexpectedEndOfInput)
            }),
            (&[0x0B, 0xFF, 0x01], 1, |kind| {
                matches!(kind, UnexpectedEndOfInput)
            }),
            (&too_deep, 256, |kind| matches!(kind, NestingTooDeep)),
            (&[0x10, 0x0A, 0x01, 0x61], 0, |kind| {
                matches!(kind, UnknownTag(0x10))
            }),
            (&[0x18, 0x01, 0x61], 0, |kind| {
                matches!(kind, UnknownTag(0x18))
            }),
            (&[0x0F, 0x01, 0x61, 0x01], 1, |kind| {
                matches!(kind, InvalidTagName)
            }),
            (&[0x0F, 0x03, 0x61, 0x2F, 0x62], 5, |kind| {
                matches!(kind, UnexpectedEndOfInput)
            }),
        ];
        for (bytes, expected_offset, expected_kind) in cases {
            let (offset, kind) = decode_error(bytes);
            assert!(expected_kind(&kind), "{bytes:02X?} gave {kind:?}");
            assert_eq!(offset, expected_offset, "{bytes:02X?} gave {kind:?}");
        }
    }

    #[test]
    fn decodes_nesting_up_to_the_limit() {
        let mut deepest_allowed = [0x0B, 0x01].repeat(128);
        deepest_allowed.push(0x01);
        deepest_allowed.extend([0x00].repeat(128));
        assert!(decode_value(&deepest_allowed).is_ok());
        let mut one_deeper = [0x0B, 0x01].repeat(129);
        one_deeper.push(0x01);
        one_deeper.extend([0x00].repeat(129));
        assert!(matches!(
            decode_value(&one_deeper).unwrap_err().kind,
            BinaryDecodeErrorKind::NestingTooDeep
        ));
    }

    #[test]
    fn reads_concatenated_values_from_a_reader() {
        let bytes = encode_values(&values("1 (a) \"s\""));
        let mut reader = Cursor::new(bytes);
        let mut printed = Vec::new();
        while let Some(value) = read_value(&mut reader).unwrap() {
            printed.push(value.to_string());
        }
        assert_eq!(printed, ["1", "(a)", "\"s\""]);

        let mut truncated = Cursor::new(vec![0x0B, 0x02, 0x01]);
        let error = read_value(&mut truncated).unwrap_err();
        assert!(matches!(
            error.kind,
            BinaryDecodeErrorKind::UnexpectedEndOfInput
        ));
        assert_eq!(error.offset, 3);
    }

    #[test]
    fn value_stream_yields_each_value_then_stops_at_an_error() {
        let mut bytes = encode_values(&values("1 (a)"));
        bytes.extend_from_slice(&[0x0B, 0x02, 0x01]);
        let mut stream = ValueStream::new(Cursor::new(bytes));
        assert_eq!(stream.next().unwrap().unwrap().to_string(), "1");
        assert_eq!(stream.next().unwrap().unwrap().to_string(), "(a)");
        let error = stream.next().unwrap().unwrap_err();
        assert!(matches!(
            error.kind,
            BinaryDecodeErrorKind::UnexpectedEndOfInput
        ));
        assert_eq!(error.offset, 12);
        assert!(stream.next().is_none());

        let empty = ValueStream::new(Cursor::new(Vec::new()));
        assert_eq!(empty.count(), 0);
    }
}
