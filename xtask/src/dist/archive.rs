//! Build and check each archive on its native platform.

mod linux;

pub use linux::verify_elf;
