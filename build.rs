use std::{env, fs, path::Path};

fn embed(root: &Path, directory: &Path, output: &mut String) {
    let mut entries: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            embed(root, &path, output);
        } else {
            let relative = path.strip_prefix(root).unwrap().to_str().unwrap();
            let source = path.canonicalize().unwrap();
            output.push_str(&format!(
                "    ({relative:?}, include_bytes!({source:?})),\n"
            ));
        }
    }
}

fn main() {
    println!("cargo::rerun-if-changed=vendor/libm");
    let root = Path::new("vendor/libm");
    let mut output = String::from("&[\n");
    embed(root, root, &mut output);
    output.push_str("]\n");
    let directory = env::var_os("OUT_DIR").unwrap();
    fs::write(Path::new(&directory).join("libm_files.rs"), output).unwrap();
}
