use std::{collections::BTreeMap, ffi::OsString, path::PathBuf};

pub const HELP: &str = "Usage: cdt [options] [file.cdt]\n    cdt create [--lib] [--name NAME] [DIRECTORY]\n    cdt add REPOSITORY [--as ALIAS] [--rev COMMIT]\n    cdt add --rust CRATE [CARGO OPTIONS]\n    cdt vendor REPOSITORY [--as ALIAS] [--rev COMMIT]\n\n\
    --runtime=PROFILE    Select hosted, libc, or bare\n\
    --script             Treat the file as top-level statements\n\
    --release            Build the native executable in release mode\n\
    -O0..-O3, -Os, -Oz   Set Rust's optimization level\n\
    -o PATH              Set the executable or exported project path\n\
    -R                   Emit a standalone Rust project\n\
    -verbose-rust        Include source locations with -R\n\
    --check              Check source and generated Rust without linking\n\
    -std=2027            Select the C∆ 2027 draft\n\
    --target TRIPLE      Select this compiler's native Linux target\n\
    --locked             Require a matching package lockfile\n\
    --cfg NAME=BOOL      Set a Boolean directive flag\n\
    --deny-unsafe        Reject unsafe code and uninspected foreign artifacts\n\
    --help               Show usage\n\
    --version            Show the cdt version";

pub enum Action {
    Help,
    Version,
    Compile(Options),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Build,
    Emit,
    Check,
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
            runtime: Runtime::Hosted,
            deny_unsafe: false,
            locked: false,
            edition: None,
            input,
            output: None,
            mode: Mode::Check,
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
    let mut edition = None;
    while let Some(argument) = args.next() {
        match (flags, argument.to_str()) {
            (true, Some("--")) => flags = false,
            (true, Some("--help" | "-h")) => return Ok(Action::Help),
            (true, Some("--version" | "-V")) => return Ok(Action::Version),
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
            (true, Some("--locked")) => locked = true,
            (true, Some("-std=2027")) => edition = Some(2027),
            (true, Some("-R")) => mode = set_mode(mode, Mode::Emit)?,
            (true, Some("--check")) => mode = set_mode(mode, Mode::Check)?,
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
    if output.is_some() && mode == Mode::Check {
        return Err("'-o' cannot be used with '--check'".into());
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
    Ok(Action::Compile(Options {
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
    }))
}

fn set_mode(current: Mode, requested: Mode) -> Result<Mode, String> {
    if current == Mode::Build || current == requested {
        Ok(requested)
    } else {
        Err("'-R' and '--check' cannot be combined".into())
    }
}

pub fn native_linux_target() -> String {
    let environment = if cfg!(target_env = "musl") {
        "musl"
    } else {
        "gnu"
    };
    format!("{}-unknown-linux-{environment}", std::env::consts::ARCH)
}
