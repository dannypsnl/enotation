use insta::assert_snapshot;

use super::{QuasiSyntax, Syntax};
use crate::parser::{self, complete};

fn syntax(input: &str) -> Syntax {
    complete(input, parser::syntax).unwrap()
}
fn quasi_syntax(input: &str) -> QuasiSyntax {
    complete(input, parser::quasisyntax).unwrap()
}

#[test]
fn parse_syntax() {
    assert_snapshot!(syntax("#'(1 2 3)"), @"#'(1 2 3)");
    assert_snapshot!(syntax("#'1"), @"#'1");
    assert_snapshot!(syntax("#'#'1"), @"#'#'1");
}

#[test]
fn parse_quasisyntax() {
    assert_snapshot!(quasi_syntax("#`(1 2 3)"), @"#`(1 2 3)");
    assert_snapshot!(quasi_syntax("#`1"), @"#`1");
    assert_snapshot!(quasi_syntax("#`(1 2 #,a)"), @"#`(1 2 #,a)");
    assert_snapshot!(quasi_syntax("#`(1 2 #,@l 3)"), @"#`(1 2 #,@l 3)");
}
