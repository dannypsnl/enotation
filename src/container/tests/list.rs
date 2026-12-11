use insta::assert_snapshot;

use super::super::*;
use crate::parser::{self, complete};

fn plist(input: &str) -> PList {
    complete(input, parser::plist).unwrap()
}
fn blist(input: &str) -> BList {
    complete(input, parser::blist).unwrap()
}
fn list(input: &str) -> List {
    complete(input, parser::list).unwrap()
}

#[test]
fn parse_plist() {
    assert_snapshot!(plist("(1 2 3)"), @"(1 2 3)");
    assert_snapshot!(plist("(1 (2 3))"), @"(1 (2 3))");
}

#[test]
fn parse_blist() {
    assert_snapshot!(blist("[1 2 3]"), @"[1 2 3]");
    assert_snapshot!(blist("[1 [2 3]]"), @"[1 [2 3]]");
}

#[test]
fn parse_list() {
    assert_snapshot!(list("(1 2 3)"), @"(1 2 3)");
    assert_snapshot!(list("[1 2 3]"), @"[1 2 3]");
    assert_snapshot!(list("(1 [2 3])"), @"(1 [2 3])");
}
