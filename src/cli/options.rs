use std::{collections::BTreeMap, ffi::OsString, path::PathBuf};

pub const HELP: &str = "Usage: cdt [options] [file.cdt]\n    cdt create [--lib] [--name NAME] [DIRECTORY]\n    cdt add REPOSITORY [--as ALIAS] [--rev COMMIT]\n    cdt add --rust CRATE [CARGO OPTIONS]\n    cdt vendor REPOSITORY [--as ALIAS] [--rev COMMIT]\n\n\
    --runtime=PROFILE    Select hosted, libc, or bare\n\
    --script             Treat the file as top-level statements\n\
    --release            Build the native executable in release mode\n\
    -O0..-O3, -Os, -Oz   Set Rust's optimization level\n\
    -o PATH              Set the executable or exported project path\n\
    -R                   Emit a standalone Rust project\n\
    -verbose-rust        Include source locations with -R\n\
    --replay-threads     Execute a bounded threaded example in a temporary test build\n\
    --require-coverage   Reject functions outside translation validation (levels 2/3)\n\
    --check-level=1|2|3  Standard checks, translation tests, or Kani validation\n\
    --check-llvm         Run LLVM consistency checks during native codegen\n\
    --check-binary       Inspect the linked Linux executable before publication\n\
    --exact-float        Require exact modeled floating arithmetic in ultra\n\
    -fanalyze            Analyze symbolic paths, memory and loop summaries\n\
    -fanalyze-ultra      Require safety and termination proofs with Z3\n\
    -Wall -Wextra        Enable logic warnings and additional checks\n\
    -Werror -w           Promote warnings to errors or silence warnings\n\
    -W[no-]NAME          Enable or disable a warning category\n\
    -W[no-]error=NAME    Set severity for one category\n\
    -std=2027            Select the C∆ 2027 draft\n\
    --target TRIPLE      Select this compiler's native Linux target\n\
    --locked             Require a matching package lockfile\n\
    --cfg NAME=BOOL      Set a Boolean directive flag\n\
    --deny-unsafe        Reject unsafe code and uninspected foreign artifacts\n\
    --contracts          Enable runtime and verification contracts\n\
    --export-lean[=direct|aeneas|generator]  Export Lean directly or via Rust\n\
    --verify=kani        Verify generated Rust and emit a JSON outcome\n\
    --verify-opt NAME    Check cdt optimizations against -O0 with Kani (default -O3)\n\
    --verify-ir NAME     Compare scalar IR and emitted Rust with Kani\n\
    --harness-file PATH  Load Rust #[kani::proof] harnesses\n\
    --harness NAME       Select a Kani proof harness\n\
    --unwind N           Set the Kani unwinding bound (10, or 5 with symbolic text)\n\
    --help               Show usage\n\
    --version            Show the cdt version";

pub enum Action {
    Help,
    Version,
    Compile(Box<Options>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Build,
    Emit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Runtime {
    Hosted,
    Libc,
    Bare,
}

impl Runtime {
    pub fn name(self) -> &'static str {
        match self {
            Self::Hosted => "hosted",
            Self::Libc => "libc",
            Self::Bare => "bare",
        }
    }

    pub fn minimal(self) -> bool {
        self != Self::Hosted
    }
}

pub struct Options {
    pub check_level: u8,
    pub require_coverage: bool,
    pub replay_threads: bool,
    pub check_binary: bool,
    pub check_llvm: bool,
    pub exact_float: bool,
    pub analysis: crate::analysis::Level,
    pub warnings: crate::analysis::Warnings,
    pub contracts: bool,
    pub lean: Option<crate::verification::Lean>,
    pub verification: Option<Box<crate::verification::kani::Request>>,
    pub deny_unsafe: bool,
    pub runtime: Runtime,
    pub locked: bool,
    pub edition: Option<u16>,
    pub input: PathBuf,
    pub output: Option<PathBuf>,
    pub mode: Mode,
    pub script: bool,
    pub release: bool,
    pub verbose: bool,
    pub optimization: &'static str,
    pub target: Option<String>,
    pub flags: BTreeMap<String, bool>,
}

impl Options {
    pub(crate) fn inspection(input: PathBuf, release: bool) -> Self {
        Self {
            check_level: 1,
            require_coverage: false,
            replay_threads: false,
            check_binary: false,
            check_llvm: false,
            exact_float: false,
            analysis: Default::default(),
            warnings: Default::default(),
            contracts: false,
            lean: None,
            verification: None,
            runtime: Runtime::Hosted,
            deny_unsafe: false,
            locked: false,
            edition: None,
            input,
            output: None,
            mode: Mode::Build,
            script: false,
            release,
            verbose: false,
            optimization: "0",
            target: None,
            flags: BTreeMap::new(),
        }
    }
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Action, String> {
    let mut args = args.into_iter();
    let mut replay_threads = false;
    let mut require_coverage = false;
    let mut check_level = None;
    let mut check_binary = false;
    let mut check_llvm = false;
    let mut exact_float = false;
    let mut analysis = None;
    let mut warnings = crate::analysis::Warnings::default();
    let mut input = None;
    let mut output = None;
    let mut mode = Mode::Build;
    let mut script = false;
    let mut release = false;
    let mut verbose = false;
    let mut optimization = None;
    let mut target = None;
    let mut flags = true;
    let mut configured = BTreeMap::new();
    let mut locked = false;
    let mut runtime = None;
    let mut deny_unsafe = false;
    let (mut contracts, mut lean) = (false, None);
    let mut opt = None;
    let mut ir = None;
    let (mut verify, mut harness_file, mut harness, mut unwind) = (false, None, None, None);
    let mut edition = None;
    while let Some(argument) = args.next() {
        match (flags, argument.to_str()) {
            (true, Some("--")) => flags = false,
            (true, Some("--help" | "-h")) => return Ok(Action::Help),
            (true, Some("--version" | "-V")) => return Ok(Action::Version),
            (true, Some(level @ ("-fanalyze" | "-fanalyze-ultra"))) => {
                if analysis.is_some() {
                    return Err("select only one analysis level".into());
                }
                analysis = Some(if level == "-fanalyze" {
                    crate::analysis::Level::Deep
                } else {
                    crate::analysis::Level::Ultra
                });
            }
            (true, Some("--replay-threads")) if !replay_threads => replay_threads = true,
            (true, Some("--require-coverage")) if !require_coverage => require_coverage = true,
            (true, Some(flag)) if flag.starts_with("--check-level=") => {
                if check_level.is_some() {
                    return Err("select only one check level".into());
                }
                check_level = Some(match flag {
                    "--check-level=1" => 1,
                    "--check-level=2" => 2,
                    "--check-level=3" => 3,
                    _ => return Err("--check-level expects 1, 2 or 3".into()),
                });
            }
            (true, Some("--check-llvm")) => check_llvm = true,
            (true, Some("--check-binary")) => check_binary = true,
            (true, Some("--exact-float")) => exact_float = true,
            (true, Some("--script")) => script = true,
            (true, Some("--release")) => release = true,
            (true, Some("-verbose-rust")) => verbose = true,
            (true, Some("--deny-unsafe")) => deny_unsafe = true,
            (true, Some(flag)) if flag.starts_with("--runtime=") => {
                if runtime.is_some() {
                    return Err("'--runtime' was provided more than once".into());
                }
                runtime = Some(match &flag["--runtime=".len()..] {
                    "hosted" => Runtime::Hosted,
                    "libc" => Runtime::Libc,
                    "bare" => Runtime::Bare,
                    _ => return Err("unsupported runtime; use hosted, libc, or bare".into()),
                });
            }
            (true, Some("--contracts")) => contracts = true,
            (
                true,
                Some(
                    flag @ ("--export-lean"
                    | "--export-lean=direct"
                    | "--export-lean=generator"
                    | "--export-lean=aeneas"),
                ),
            ) => {
                use crate::verification::Lean;
                if lean.is_some() {
                    return Err("select only one Lean exporter".into());
                }
                lean = Some(if flag == "--export-lean=aeneas" {
                    Lean::Aeneas
                } else if flag == "--export-lean=generator" {
                    Lean::Generator
                } else {
                    Lean::Direct
                });
                contracts = true;
            }
            (true, Some("--verify=kani")) => verify = true,
            (true, Some("--verify-opt")) if opt.is_none() => {
                verify = true;
                opt = Some(
                    args.next()
                        .and_then(|s| s.into_string().ok())
                        .filter(|s| !s.starts_with('-'))
                        .ok_or("--verify-opt requires a function name")?,
                );
            }
            (true, Some("--verify-ir")) if ir.is_none() => {
                verify = true;
                ir = Some(
                    args.next()
                        .and_then(|s| s.into_string().ok())
                        .filter(|s| !s.starts_with("-"))
                        .ok_or("--verify-ir requires a function name")?,
                );
            }
            (true, Some("--harness-file")) if harness_file.is_none() => {
                harness_file = Some(PathBuf::from(
                    args.next()
                        .ok_or("--harness-file needs a Rust source path")?,
                ));
            }
            (true, Some("--harness")) if harness.is_none() => {
                harness = Some(
                    args.next()
                        .and_then(|value| value.into_string().ok())
                        .filter(|name| !name.starts_with('-') && !name.is_empty())
                        .ok_or("--harness needs a name")?,
                );
            }
            (true, Some("--unwind")) if unwind.is_none() => {
                unwind = Some(
                    args.next()
                        .and_then(|value| value.to_str()?.parse::<u32>().ok())
                        .filter(|bound| *bound > 0)
                        .ok_or("--unwind needs a positive integer")?,
                );
            }
            (true, Some("--locked")) => locked = true,
            (true, Some("-std=2027")) => edition = Some(2027),
            (true, Some("-R")) => mode = Mode::Emit,
            (true, Some(w)) if w == "-w" || w.starts_with("-W") => warnings.parse(w)?,
            (true, Some("--cfg")) => {
                let raw = args
                    .next()
                    .ok_or("'--cfg' requires NAME=true or NAME=false")?;
                let text = raw.to_str().ok_or("invalid configuration flag")?;
                let (name, value) = text
                    .split_once('=')
                    .ok_or("expected NAME=true or NAME=false")?;
                if !crate::config::valid_name(name)
                    || matches!(name, "__WIN32__" | "__UNIX__" | "__DEBUG__" | "__RELEASE__")
                {
                    return Err(format!("invalid or reserved configuration flag '{name}'"));
                }
                let value = value
                    .parse::<bool>()
                    .map_err(|_| "expected NAME=true or NAME=false")?;
                if configured
                    .insert(name.to_owned(), value)
                    .is_some_and(|previous| previous != value)
                {
                    return Err(format!(
                        "conflicting values for configuration flag '{name}'"
                    ));
                }
            }
            (true, Some("-o")) => {
                if output.is_some() {
                    return Err("'-o' was provided more than once".into());
                }
                output = Some(PathBuf::from(
                    args.next().ok_or("'-o' requires an output path")?,
                ));
            }
            (true, Some("--target")) => {
                if target.is_some() {
                    return Err("'--target' was provided more than once".into());
                }
                let requested = args
                    .next()
                    .ok_or("'--target' requires a triple")?
                    .into_string()
                    .map_err(|_| "invalid target triple")?;
                if requested != native_linux_target() {
                    return Err(format!(
                        "this release of cdt supports only its native Linux target ({})",
                        native_linux_target()
                    ));
                }
                target = Some(requested);
            }
            (true, Some("-O")) => optimization = Some("1"),
            (true, Some("-O0")) => optimization = Some("0"),
            (true, Some("-O1")) => optimization = Some("1"),
            (true, Some("-O2")) => optimization = Some("2"),
            (true, Some("-O3")) => optimization = Some("3"),
            (true, Some("-Os")) => optimization = Some("s"),
            (true, Some("-Oz")) => optimization = Some("z"),
            (true, Some(flag)) if flag.starts_with("-std=") => {
                return Err("unsupported standard; use -std=2027".into());
            }
            (true, Some(flag)) if flag.starts_with('-') => {
                return Err(format!("unsupported option '{flag}'"));
            }
            _ if input.is_some() => return Err("expected exactly one input file".into()),
            _ => input = Some(PathBuf::from(argument)),
        }
    }
    if verbose && mode != Mode::Emit {
        return Err("'-verbose-rust' requires '-R'".into());
    }
    let runtime = runtime.unwrap_or(Runtime::Hosted);
    if runtime.minimal()
        && !cfg!(all(
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        ))
    {
        return Err(format!(
            "--runtime={} currently requires x86_64-unknown-linux-gnu",
            runtime.name()
        ));
    }
    if runtime.minimal() && deny_unsafe {
        return Err(format!(
            "--runtime={} requires a platform I/O boundary that uses unsafe Rust",
            runtime.name()
        ));
    }
    if lean.is_some()
        && (verify
            || mode != Mode::Build
            || release
            || runtime.minimal()
            || (lean != Some(crate::verification::Lean::Generator)
                && optimization.is_some_and(|l| l != "0")))
    {
        return Err("--export-lean generates a Lean file in the hosted profile".into());
    }
    if !verify && (harness_file.is_some() || harness.is_some() || unwind.is_some()) {
        return Err("harness options require --verify=kani".into());
    }
    if verify
        && (mode != Mode::Build
            || release
            || output.is_some()
            || runtime.minimal()
            || (opt.is_none() && optimization.is_some_and(|level| level != "0")))
    {
        return Err("--verify=kani uses the hosted -O0 profile with no executable output".into());
    }
    if ir.is_some() && (harness.is_some() || harness_file.is_some()) {
        return Err("--verify-ir generates its own harness".into());
    }
    if opt.is_some() {
        if ir.is_some() || harness.is_some() || harness_file.is_some() || optimization == Some("0")
        {
            return Err(
                "--verify-opt needs a nonzero optimization level and its own harness".into(),
            );
        }
        optimization.get_or_insert("3");
    }
    let check_level = check_level.unwrap_or(1);
    if replay_threads && check_level < 2 {
        return Err("--replay-threads requires --check-level=2 or 3".into());
    }
    if require_coverage && check_level < 2 {
        return Err("--require-coverage requires --check-level=2 or 3".into());
    }
    if check_llvm && (mode == Mode::Emit || verify || lean.is_some()) {
        return Err("--check-llvm requires a native build".into());
    }
    if check_binary && (mode == Mode::Emit || verify || lean.is_some()) {
        return Err("--check-binary requires an executable build".into());
    }
    if check_level > 1 && (verify || lean.is_some() || runtime.minimal()) {
        return Err("translation checks require a hosted build or Rust export".into());
    }
    let analysis = analysis.unwrap_or_default();
    if exact_float && analysis != crate::analysis::Level::Ultra {
        return Err("--exact-float requires -fanalyze-ultra".into());
    }
    if analysis == crate::analysis::Level::Ultra {
        contracts = true;
    }
    if analysis == crate::analysis::Level::Deep {
        warnings.deep = true;
    }
    let verification = verify.then(|| {
        Box::new(crate::verification::kani::Request {
            ir,
            opt,
            file: harness_file,
            harness,
            unwind,
        })
    });
    Ok(Action::Compile(Box::new(Options {
        replay_threads,
        require_coverage,
        check_level,
        check_binary,
        check_llvm,
        exact_float,
        analysis,
        warnings,
        contracts,
        lean,
        verification,
        deny_unsafe,
        runtime,
        locked,
        edition,
        input: match input {
            Some(input) => input,
            None => crate::packages::default_entry()?,
        },
        output,
        mode,
        script,
        release,
        verbose,
        optimization: optimization.unwrap_or(if release { "3" } else { "0" }),
        target,
        flags: configured,
    })))
}

pub fn native_linux_target() -> String {
    let environment = if cfg!(target_env = "musl") {
        "musl"
    } else {
        "gnu"
    };
    format!("{}-unknown-linux-{environment}", std::env::consts::ARCH)
}
