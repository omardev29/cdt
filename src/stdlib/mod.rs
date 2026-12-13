use std::{fs, io, path::Path};

const MANIFEST: &str = include_str!("../../vendor/cdelta-std/Cargo.toml");
const LIB: &str = include_str!("../../vendor/cdelta-std/src/lib.rs");
const CONSOLE: &str = include_str!("../../vendor/cdelta-std/src/console/mod.rs");
const COLLECTIONS: &str = include_str!("../../vendor/cdelta-std/src/collections/mod.rs");
const CONSOLE_TESTS: &str = include_str!("../../vendor/cdelta-std/src/console/tests.rs");
const RANGE: &str = include_str!("../../vendor/cdelta-std/src/range/mod.rs");
const RANGE_TESTS: &str = include_str!("../../vendor/cdelta-std/src/range/tests.rs");
const RANGE_SLICE: &str = include_str!("../../vendor/cdelta-std/src/range/slice.rs");

pub fn write_into(root: &Path) -> io::Result<()> {
    fs::create_dir_all(root.join("src/console"))?;
    fs::create_dir_all(root.join("src/collections"))?;
    fs::write(root.join("src/collections/mod.rs"), COLLECTIONS)?;
    fs::create_dir_all(root.join("src/range"))?;
    fs::write(root.join("src/range/mod.rs"), RANGE)?;
    fs::write(root.join("src/range/slice.rs"), RANGE_SLICE)?;
    fs::write(root.join("src/range/tests.rs"), RANGE_TESTS)?;
    fs::write(root.join("Cargo.toml"), MANIFEST)?;
    fs::write(root.join("src/lib.rs"), LIB)?;
    fs::write(root.join("src/console/mod.rs"), CONSOLE)?;
    fs::write(root.join("src/console/tests.rs"), CONSOLE_TESTS)
}
