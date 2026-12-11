use insta::assert_snapshot;

use super::super::*;
use crate::parser::{self, complete};

fn vector(input: &str) -> Vector {
    complete(input, parser::vector).unwrap()
}

#[test]
fn parse_vector() {
    assert_snapshot!(vector("#(1 2 3)"), @"#(1 2 3)");
    assert_snapshot!(vector("#[1 2 3]"), @"#[1 2 3]");
    assert_snapshot!(vector("#(1 #(2 3))"), @"#(1 #(2 3))");
}
