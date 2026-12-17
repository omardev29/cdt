use std::{collections::BTreeSet, fs, io, path::Path};

const MANIFEST: &str = include_str!("../../vendor/cdelta-std/Cargo.toml");
const LIB: &str = include_str!("../../vendor/cdelta-std/src/lib.rs");
const SERVICES: &[(&str, &str)] = &[
    (
        "thread",
        include_str!("../../vendor/cdelta-std/src/thread/mod.rs"),
    ),
    (
        "task",
        include_str!("../../vendor/cdelta-std/src/task/mod.rs"),
    ),
    (
        "cli",
        include_str!("../../vendor/cdelta-std/src/cli/mod.rs"),
    ),
    (
        "schedule",
        include_str!("../../vendor/cdelta-std/src/schedule/mod.rs"),
    ),
    (
        "watchsys",
        include_str!("../../vendor/cdelta-std/src/watchsys/mod.rs"),
    ),
    (
        "files",
        include_str!("../../vendor/cdelta-std/src/files/mod.rs"),
    ),
    (
        "math",
        include_str!("../../vendor/cdelta-std/src/math/mod.rs"),
    ),
    (
        "random",
        include_str!("../../vendor/cdelta-std/src/random/mod.rs"),
    ),
    (
        "text",
        include_str!("../../vendor/cdelta-std/src/text/mod.rs"),
    ),
    (
        "time",
        include_str!("../../vendor/cdelta-std/src/time/mod.rs"),
    ),
];
const SCHEDULE_FILES: &[(&str, &[u8])] = &[
    (
        "planner.rs",
        include_bytes!("../../vendor/cdelta-std/src/schedule/planner.rs"),
    ),
    (
        "state.rs",
        include_bytes!("../../vendor/cdelta-std/src/schedule/state.rs"),
    ),
    (
        "calendar/mod.rs",
        include_bytes!("../../vendor/cdelta-std/src/schedule/calendar/mod.rs"),
    ),
    (
        "calendar/civil.rs",
        include_bytes!("../../vendor/cdelta-std/src/schedule/calendar/civil.rs"),
    ),
    (
        "calendar/zone.rs",
        include_bytes!("../../vendor/cdelta-std/src/schedule/calendar/zone.rs"),
    ),
    (
        "calendar/tzdb.bin",
        include_bytes!("../../vendor/cdelta-std/src/schedule/calendar/tzdb.bin"),
    ),
];
const CONSOLE: &str = include_str!("../../vendor/cdelta-std/src/console/mod.rs");
const COLLECTIONS: &str = include_str!("../../vendor/cdelta-std/src/collections/mod.rs");
const CONSOLE_TESTS: &str = include_str!("../../vendor/cdelta-std/src/console/tests.rs");
const RANGE: &str = include_str!("../../vendor/cdelta-std/src/range/mod.rs");
const RANGE_TESTS: &str = include_str!("../../vendor/cdelta-std/src/range/tests.rs");
const RANGE_SLICE: &str = include_str!("../../vendor/cdelta-std/src/range/slice.rs");

pub fn write_into(root: &Path, features: &BTreeSet<&str>) -> io::Result<()> {
    for (name, source) in SERVICES {
        let module = root.join("src").join(name);
        fs::create_dir_all(&module)?;
        fs::write(module.join("mod.rs"), source)?;
    }
    if features.contains("schedule") {
        let schedule = root.join("src/schedule");
        fs::create_dir_all(schedule.join("calendar"))?;
        for (name, data) in SCHEDULE_FILES {
            fs::write(schedule.join(name), data)?;
        }
    }
    if features.contains("cli") {
        let cli = root.join("src/cli");
        fs::write(
            cli.join("config.rs"),
            include_str!("../../vendor/cdelta-std/src/cli/config.rs"),
        )?;
        fs::write(
            cli.join("tests.rs"),
            include_str!("../../vendor/cdelta-std/src/cli/tests.rs"),
        )?;
    }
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
