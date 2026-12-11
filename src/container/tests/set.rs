use insta::assert_snapshot;

use super::super::*;
use crate::parser::{self, complete};

fn set(input: &str) -> Set {
    complete(input, parser::set).unwrap()
}

#[test]
fn parse_set() {
    assert_snapshot!(set("#{1 2 3}"), @"#{1 2 3}");
    assert_snapshot!(set("#{1 #{2 3}}"), @"#{1 #{2 3}}");
}
