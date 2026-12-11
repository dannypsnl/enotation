use insta::assert_snapshot;

use super::{QuasiQuote, Quote};
use crate::parser::{self, complete};

fn quote(input: &str) -> Quote {
    complete(input, parser::quote).unwrap()
}
fn quasi_quote(input: &str) -> QuasiQuote {
    complete(input, parser::quasiquote).unwrap()
}

#[test]
fn parse_quote() {
    assert_snapshot!(quote("'(1 2 3)"), @"'(1 2 3)");
    assert_snapshot!(quote("'1"), @"'1");
    assert_snapshot!(quote("''1"), @"''1");
}

#[test]
fn parse_quasi_quote_and_unquoting() {
    assert_snapshot!(quasi_quote("`(1 2 3)"), @"`(1 2 3)");
    assert_snapshot!(quasi_quote("`(1 2 ,a)"), @"`(1 2 ,a)");
    assert_snapshot!(quasi_quote("`(1 ,@b)"), @"`(1 ,@b)");
}
