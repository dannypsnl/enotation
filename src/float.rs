use std::fmt::{Display, Formatter, Result as FormatResult};

use num_bigint::BigUint;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Float {
    Finite(Decimal),
    PositiveInfinity,
    NegativeInfinity,
    NotANumber,
}

#[derive(Debug, Clone)]
pub struct Decimal {
    pub negative: bool,
    pub significand: BigUint,
    pub fraction_digits: usize,
}

impl Decimal {
    pub(crate) fn from_decimal_text(text: &str) -> Self {
        let digits = text.replace('_', "");
        let (negative, unsigned) = match digits.strip_prefix('-') {
            Some(unsigned) => (true, unsigned),
            None => (false, digits.strip_prefix('+').unwrap_or(&digits)),
        };
        let (integer_part, fraction_part) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        Decimal {
            negative,
            significand: format!("{integer_part}{fraction_part}")
                .parse()
                .expect("decimal digits accepted by BigUint"),
            fraction_digits: fraction_part.len(),
        }
    }

    pub fn normalized(&self) -> Decimal {
        let ten = BigUint::from(10u8);
        let mut significand = self.significand.clone();
        let mut fraction_digits = self.fraction_digits;
        while fraction_digits > 0 && &significand % &ten == BigUint::ZERO {
            significand /= &ten;
            fraction_digits -= 1;
        }
        Decimal {
            negative: self.negative && significand != BigUint::ZERO,
            significand,
            fraction_digits,
        }
    }

    pub fn to_f64(&self) -> f64 {
        self.to_string()
            .parse()
            .expect("decimal syntax accepted by f64")
    }
}

impl PartialEq for Decimal {
    fn eq(&self, other: &Self) -> bool {
        let this = self.normalized();
        let other = other.normalized();
        (this.negative, this.fraction_digits, this.significand)
            == (other.negative, other.fraction_digits, other.significand)
    }
}

impl Eq for Decimal {}

impl Float {
    pub(crate) fn from_literal_text(text: &str) -> Self {
        match text {
            "+inf.0" => Float::PositiveInfinity,
            "-inf.0" => Float::NegativeInfinity,
            "+nan.0" | "-nan.0" => Float::NotANumber,
            decimal => Float::Finite(Decimal::from_decimal_text(decimal)),
        }
    }

    pub(crate) fn is_special_literal(text: &str) -> bool {
        matches!(text, "+inf.0" | "-inf.0" | "+nan.0" | "-nan.0")
    }

    pub fn to_f64(&self) -> f64 {
        match self {
            Float::Finite(decimal) => decimal.to_f64(),
            Float::PositiveInfinity => f64::INFINITY,
            Float::NegativeInfinity => f64::NEG_INFINITY,
            Float::NotANumber => f64::NAN,
        }
    }
}

impl From<f64> for Float {
    fn from(value: f64) -> Self {
        if value.is_nan() {
            Float::NotANumber
        } else if value == f64::INFINITY {
            Float::PositiveInfinity
        } else if value == f64::NEG_INFINITY {
            Float::NegativeInfinity
        } else {
            Float::Finite(Decimal::from_decimal_text(&value.to_string()))
        }
    }
}

impl Display for Decimal {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        let digits = self.significand.to_string();
        let digits = format!("{digits:0>width$}", width = self.fraction_digits + 1);
        let (integer_part, fraction_part) = digits.split_at(digits.len() - self.fraction_digits);
        let fraction_part = if fraction_part.is_empty() {
            "0"
        } else {
            fraction_part
        };
        let sign = if self.negative { "-" } else { "" };
        write!(formatter, "{sign}{integer_part}.{fraction_part}")
    }
}

impl Display for Float {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FormatResult {
        match self {
            Float::Finite(decimal) => write!(formatter, "{decimal}"),
            Float::PositiveInfinity => write!(formatter, "+inf.0"),
            Float::NegativeInfinity => write!(formatter, "-inf.0"),
            Float::NotANumber => write!(formatter, "+nan.0"),
        }
    }
}
