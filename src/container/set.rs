use std::fmt::Display;

use crate::{ENotation, SetDebugFileName};

#[derive(Debug, Clone)]
pub struct Set {
    pub elems: Vec<ENotation>,
}

impl SetDebugFileName for Set {
    fn set_debug_file_name(&mut self, file_name: &str) {
        for elem in self.elems.iter_mut() {
            elem.set_debug_file_name(file_name);
        }
    }
}

impl Display for Set {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "#{{")?;
        for (i, v) in self.elems.iter().enumerate() {
            if i == 0 {
                write!(f, "{}", v)?;
            } else {
                write!(f, " {}", v)?;
            }
        }
        write!(f, "}}")
    }
}
