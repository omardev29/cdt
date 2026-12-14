use std::ffi::OsString;

pub struct Install {
    pub vendor: bool,
    pub source: String,
    pub alias: Option<String>,
    pub revision: Option<String>,
}

pub(super) fn install(
    vendor: bool,
    args: impl Iterator<Item = OsString>,
) -> Result<Install, String> {
    let mut args = args.map(|arg| {
        arg.into_string()
            .map_err(|_| "dependency arguments must be UTF-8")
    });
    let mut source = None;
    let mut alias = None;
    let mut revision = None;
    while let Some(arg) = args.next().transpose()? {
        match arg.as_str() {
            "--as" if alias.is_none() => alias = Some(args.next().transpose()?.ok_or("--as needs an alias")?),
            "--rev" if revision.is_none() => revision = Some(args.next().transpose()?.ok_or("--rev needs a revision")?),
            "--rust" => return Err("this release installs native C∆ packages; Rust integration is scheduled for cdt 0.11".into()),
            _ if arg.starts_with('-') => return Err(format!("unknown or repeated dependency option '{arg}'")),
            _ if source.is_none() => source = Some(arg),
            _ => return Err("expected exactly one Git repository".into()),
        }
    }
    Ok(Install {
        vendor,
        source: source.ok_or("expected a Git URL or owner/repository")?,
        alias,
        revision,
    })
}

pub struct Create {
    pub library: bool,
    pub path: std::path::PathBuf,
    pub name: Option<String>,
}

pub(super) fn create(args: impl Iterator<Item = OsString>) -> Result<Create, String> {
    let mut args = args;
    let mut path = None;
    let mut library = false;
    let mut name = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--lib") if !library => library = true,
            Some("--name") if name.is_none() => {
                let value = args.next().ok_or("--name needs a project name")?;
                name = Some(
                    value
                        .into_string()
                        .map_err(|_| "project name must be UTF-8")?,
                );
            }
            Some(flag) if flag.starts_with('-') => {
                return Err(format!("unknown or repeated create option '{flag}'"));
            }
            _ if path.is_none() => path = Some(arg.into()),
            _ => return Err("expected at most one project directory".into()),
        }
    }
    Ok(Create {
        library,
        path: path.unwrap_or_else(|| ".".into()),
        name,
    })
}
