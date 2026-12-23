use super::Schedule;
use std::{fs, path::Path};

impl Schedule {
    // Replace only the console sinks of the disposable Cargo project.
    // The Rust being tested, including spawn, join and Drop, is untouched.
    pub fn replay(&self, root: &Path) -> Result<String, String> {
        if self.workers == 0 || self.graph.0.is_empty() {
            return Err("--replay-threads needs observable writes and at least one worker".into());
        }
        let file = root.join("cdelta-std/src/console/mod.rs");
        let mut src = fs::read_to_string(&file).map_err(|e| e.to_string())?;
        for (stream, fd) in [("stdout", 1), ("stderr", 2)] {
            let target = format!("write_to(&mut io::{stream}().lock(), value, newline)");
            if src.matches(&target).count() != 1 {
                return Err("unrecognized console sink".into());
            }
            src = src.replace(
                &target,
                &format!(
                    r#"{{
                let mut trace=TRACE.lock().unwrap();
                assert!(trace.len()<64);
                trace.push(format!("{fd}:{{newline}}:{{value}}"));
                Ok(())
            }}"#
                ),
            );
        }
        src.push_str("\npub static TRACE: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());\n");
        fs::write(file, src).map_err(|e| e.to_string())?;
        Ok(format!(
            r#"
#[test] fn replay_workers() {{
    let events:&[(u64,&str)] = &{:?};
    let (done,wait)=std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {{
        if matches!(wait.recv_timeout(std::time::Duration::from_secs(10)),Err(std::sync::mpsc::RecvTimeoutError::Timeout)) {{
            eprintln!("thread replay timeout");
            std::process::exit(1)
        }}
    }});
    for _ in 0..16 {{
        assert!(super::cdt_entry().is_ok(),"unexpected entry error");
        let writes=std::mem::take(&mut *cdelta_std::console::TRACE.lock().unwrap());
        assert_eq!(events.len(),writes.len(),"missing or extra write");
        let mut states=std::collections::BTreeSet::from([0u64]);
        for w in writes {{
            let mut next=std::collections::BTreeSet::new();
            for s in states {{
                for (i,&(deps,label)) in events.iter().enumerate(){{
                    let bit=1u64<<i;
                    if deps & !s==0 && bit&s==0 && label==w {{next.insert(s|bit);}}
                }}
            }}
            assert!(!next.is_empty(),"disallowed Rust write {{w:?}}");
            states=next;
        }}
    }}
    let _=done.send(());
}}
"#,
            self.graph.0
        ))
    }
}
