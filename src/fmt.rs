//! `pg fmt`: placeholder, replaced by the token-based formatter.

use crate::diag::Result;

pub fn format(src: &str, _file: u32) -> Result<String> {
    Ok(src.to_string())
}
