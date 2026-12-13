#![allow(dead_code)]

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT: AtomicU64 = AtomicU64::new(0);

pub struct Case {
    dir: PathBuf,
}

impl Case {
    pub fn new(source: &str) -> Self {
        let dir = env::temp_dir().join(format!(
            "cdt-test-{}-{}-{}",
            std::process::id(),
            timestamp(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("program.cdt"), source).unwrap();
        Self { dir }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    pub fn cdt(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_cdt"))
            .current_dir(&self.dir)
            .args(arguments)
            .output()
            .unwrap()
    }

    pub fn build_and_run(&self, script: bool) -> Output {
        self.build_and_run_at(script, "-O3")
    }

    pub fn build_and_run_at(&self, script: bool, optimization: &str) -> Output {
        let mut args = vec!["program.cdt", "--release", optimization, "-o", "program"];
        if script {
            args.push("--script");
        }
        let built = self.cdt(&args);
        assert!(built.status.success(), "cdt failed:\n{}", stderr(&built));
        Command::new(self.path("program"))
            .current_dir(&self.dir)
            .output()
            .unwrap()
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

pub fn cargo_project(path: &Path) -> Output {
    Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(path)
        .args(["run", "--quiet", "--frozen", "--release"])
        .arg("--target-dir")
        .arg(path.join("target"))
        .output()
        .unwrap()
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn timestamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos()
}

pub struct Inputs {
    seed: u64,
    state: u64,
}

impl Inputs {
    pub fn new(name: &str) -> Self {
        let base = env::var("CDT_TEST_SEED").ok().map_or_else(
            || timestamp() as u64 ^ u64::from(std::process::id()),
            |text| text.parse().expect("CDT_TEST_SEED must be a decimal u64"),
        );
        let offset = name.bytes().fold(0_u64, |hash, byte| {
            hash.wrapping_mul(31).wrapping_add(u64::from(byte))
        });
        eprintln!("{name}: CDT_TEST_SEED={base}");
        Self {
            seed: base,
            state: base ^ offset,
        }
    }

    pub fn next(&mut self, min: i64, max: i64) -> i64 {
        // SplitMix64 is deterministic for replay and needs no external crate.
        self.state = self.state.wrapping_add(0x9e3779b97f4a7c15);
        let mut value = self.state;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
        value ^= value >> 31;
        min + (value % (max - min + 1) as u64) as i64
    }

    pub fn expect(self, source: &str, script: bool, stdout: &str, status: i32) {
        eprintln!("CDT_TEST_SEED={}\n{source}", self.seed);
        let output = Case::new(source).build_and_run(script);
        assert_eq!(output.status.code(), Some(status), "{}", stderr(&output));
        assert_eq!(String::from_utf8(output.stdout).unwrap(), stdout);
        assert!(output.stderr.is_empty());
    }
}
