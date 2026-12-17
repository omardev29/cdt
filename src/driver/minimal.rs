use std::{collections::BTreeSet, fs, io, path::Path};

use crate::cli::Runtime;

const START: &str = include_str!("../backend/rust/minimal/start.rs");
const CONSOLE: &str = include_str!("../backend/rust/minimal/console.rs");
const LIBC: &str = include_str!("../backend/rust/minimal/libc.rs");
const BARE: &str = include_str!("../backend/rust/minimal/bare.rs");
const DICTIONARY: &str = include_str!("../backend/rust/minimal/dictionary.rs");
const RANDOM: &str = include_str!("../../vendor/cdelta-std/src/random/mod.rs");
const MINIMAL_RANDOM_HOST: &str = include_str!("../backend/rust/minimal/random-host.inc");
const RANGE: &str = include_str!("../../vendor/cdelta-std/src/range/mod.rs");
const SLICE: &str = include_str!("../../vendor/cdelta-std/src/range/slice.rs");
const RANGE_TESTS: &str = include_str!("../../vendor/cdelta-std/src/range/tests.rs");

pub(super) fn write(root: &Path, runtime: Runtime, modules: &BTreeSet<&str>) -> io::Result<()> {
    if modules.contains("libm") {
        const LIBM: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/libm_files.rs"));
        for (name, contents) in LIBM {
            let path = root.join("libm").join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, contents)?;
        }
    }
    let source = root.join("src/minimal");
    fs::create_dir(&source)?;
    fs::write(source.join("start.rs"), START)?;
    fs::write(source.join("console.rs"), CONSOLE)?;
    if runtime == Runtime::Bare {
        fs::write(source.join("bare.rs"), BARE)?;
    } else {
        fs::write(source.join("libc.rs"), LIBC)?;
    }
    if modules.contains("range") {
        let directory = source.join("range");
        fs::create_dir(&directory)?;
        fs::write(directory.join("mod.rs"), RANGE)?;
        fs::write(directory.join("slice.rs"), SLICE)?;
        fs::write(directory.join("tests.rs"), RANGE_TESTS)?;
    }
    if modules.contains("collections") {
        fs::write(source.join("dictionary.rs"), DICTIONARY)?;
    }
    if modules.contains("random") {
        let begin = RANDOM.find("fn with_rng").unwrap();
        let end = RANDOM.find("pub fn integer(a:").unwrap();
        let random = format!(
            "use alloc::string::ToString;\nuse core::{{cell::RefCell, fmt}};\n{}{}{}",
            &RANDOM[RANDOM.find('\n').unwrap()..begin],
            MINIMAL_RANDOM_HOST,
            &RANDOM[end..RANDOM.find("#[cfg(test)]").unwrap()],
        );
        fs::write(source.join("random.rs"), random)?;
    }
    let mut build =
        String::from("fn main() {\n    println!(\"cargo::rustc-check-cfg=cfg(cdt_bare)\");\n");
    if runtime == Runtime::Bare {
        build.push_str("    println!(\"cargo::rustc-cfg=cdt_bare\");\n");
        for flag in ["-nostartfiles", "-static", "-no-pie"] {
            build.push_str(&format!(
                "    println!(\"cargo::rustc-link-arg={flag}\");\n"
            ));
        }
    }
    build.push_str("}\n");
    fs::write(root.join("build.rs"), build)
}
