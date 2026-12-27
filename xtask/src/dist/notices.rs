//! Notices for the packages compiled to produce one archive.

mod about;
mod legal_files;

pub use about::{dependency_licenses, resolved_licenses};
pub use legal_files::source_notices;
