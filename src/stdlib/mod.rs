use std::{fs, io, path::Path};

const MANIFEST: &str = include_str!("../../vendor/cdelta-std/Cargo.toml");
const LIB: &str = include_str!("../../vendor/cdelta-std/src/lib.rs");
const CONSOLE: &str = include_str!("../../vendor/cdelta-std/src/console/mod.rs");
const CONSOLE_TESTS: &str = include_str!("../../vendor/cdelta-std/src/console/tests.rs");

pub fn write_into(root: &Path) -> io::Result<()> {
    fs::create_dir_all(root.join("src/console"))?;
    fs::write(root.join("Cargo.toml"), MANIFEST)?;
    fs::write(root.join("src/lib.rs"), LIB)?;
    fs::write(root.join("src/console/mod.rs"), CONSOLE)?;
    fs::write(root.join("src/console/tests.rs"), CONSOLE_TESTS)
}
