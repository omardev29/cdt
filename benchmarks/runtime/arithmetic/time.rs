use std::{
    env,
    fs::File,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const LANGUAGES: [&str; 3] = ["cdelta", "rust", "c"];

fn main() {
    let dir = env::args_os()
        .nth(1)
        .expect("expected the benchmark build directory");
    let dir = Path::new(&dir);
    let mut large_checksum = None;
    println!("workload\tlanguage\truns\tmedian_ms\tmin_ms\tmax_ms\tmedian_cpu_ms\tchecksum");
    for (workload, runs) in [("small", 31), ("large", 9), ("runtime", 9)] {
        let runtime = workload == "runtime";
        let measure_cpu = workload != "small";
        let mut cpu: [Vec<f64>; 3] = Default::default();
        let mut times: [Vec<Duration>; 3] = Default::default();
        let mut checksum = None;
        for round in 0..=runs {
            for index in 0..LANGUAGES.len() {
                let index = (round + index) % LANGUAGES.len();
                let language = LANGUAGES[index];
                let exe = dir.join(format!("{workload}-{language}"));
                let mut command = if measure_cpu {
                    let mut wrapper = Command::new("bash");
                    wrapper
                        .env("LC_ALL", "C")
                        .args(["-c", r#"TIMEFORMAT=$'%R\t%U\t%S'; time "$1""#, "time"])
                        .arg(exe);
                    wrapper
                } else {
                    Command::new(exe)
                };
                if runtime {
                    command.stdin(File::open(dir.join("input")).unwrap());
                } else {
                    command.stdin(Stdio::null());
                }
                let start = Instant::now();
                let result = command.output().unwrap();
                let elapsed = start.elapsed();
                assert!(
                    result.status.success(),
                    "{workload}/{language}: {:?}",
                    result.stderr
                );
                let timing = String::from_utf8(result.stderr).unwrap();
                let (elapsed, cpu_time) = if measure_cpu {
                    let fields: Vec<_> = timing
                        .trim()
                        .split_ascii_whitespace()
                        .map(|field| field.parse::<f64>().unwrap())
                        .collect();
                    let [wall, user, system] = fields.as_slice() else {
                        panic!("expected Bash's wall and CPU durations: {timing}");
                    };
                    (
                        Duration::from_secs_f64(*wall),
                        Some((user + system) * 1_000.0),
                    )
                } else {
                    assert!(timing.is_empty(), "{workload}/{language}: {timing}");
                    (elapsed, None)
                };
                let actual = String::from_utf8(result.stdout)
                    .unwrap()
                    .trim()
                    .parse::<u64>()
                    .unwrap();
                assert_eq!(
                    *checksum.get_or_insert(actual),
                    actual,
                    "{workload}/{language}"
                );
                if round > 0 {
                    times[index].push(elapsed);
                    if let Some(value) = cpu_time {
                        cpu[index].push(value);
                    }
                }
            }
        }
        let checksum = checksum.unwrap();
        if workload == "large" {
            large_checksum = Some(checksum);
        }
        if runtime {
            assert_eq!(large_checksum, Some(checksum));
            for language in LANGUAGES {
                let result = Command::new(dir.join(format!("runtime-{language}")))
                    .stdin(File::open(dir.join("zero-input")).unwrap())
                    .output()
                    .unwrap();
                assert!(result.status.success(), "{language}");
                assert_eq!(result.stdout, b"0\n", "{language}");
            }
        }
        let ms = |value: Duration| value.as_secs_f64() * 1_000.0;
        for ((language, times), cpu) in LANGUAGES.into_iter().zip(&mut times).zip(&mut cpu) {
            times.sort_unstable();
            cpu.sort_unstable_by(f64::total_cmp);
            let cpu_ms = cpu
                .get(runs / 2)
                .map_or_else(|| "-".into(), |value| format!("{value:.0}"));
            println!(
                "{workload}\t{language}\t{runs}\t{:.3}\t{:.3}\t{:.3}\t{cpu_ms}\t{checksum}",
                ms(times[runs / 2]),
                ms(times[0]),
                ms(times[runs - 1]),
            );
        }
    }
}
