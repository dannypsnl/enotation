use insta::assert_snapshot;

use super::super::*;
use crate::parser::{self, complete};

fn object_pair(input: &str) -> ObjectPair {
    complete(input, parser::object_pair).unwrap()
}

fn object(input: &str) -> Object {
    complete(input, parser::object).unwrap()
}

#[test]
fn parse_object_pair() {
    assert_snapshot!(object_pair("a : 1"), @"a : 1");
}

#[test]
fn parse_object() {
    assert_snapshot!(object("{a : 1, b : 2, c : 3}"), @"{a : 1, b : 2, c : 3}");
    assert_snapshot!(object("{a : 1, b : {c : 2, d : 3}}"), @"{a : 1, b : {c : 2, d : 3}}");
}
