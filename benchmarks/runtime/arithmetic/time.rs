use std::{
    env,
    fs::File,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const LANGUAGES: [&str; 3] = ["cdelta", "rust", "c"];

struct Workload {
    name: &'static str,
    runs: usize,
    checksum: u64,
    reference_us: [u64; 3],
}

const WORKLOADS: [Workload; 3] = [
    Workload {
        name: "small",
        runs: 31,
        checksum: 1_288_868_672,
        reference_us: [907, 966, 692],
    },
    Workload {
        name: "large",
        runs: 9,
        checksum: 2_719_766_912,
        reference_us: [204_000, 205_000, 185_000],
    },
    Workload {
        name: "runtime",
        runs: 9,
        checksum: 2_719_766_912,
        reference_us: [205_000, 218_000, 201_000],
    },
];

fn deadline(reference_us: u64) -> Duration {
    Duration::from_nanos(reference_us * 1_200)
}

fn over_budget(median: Duration, reference_us: u64) -> bool {
    median > deadline(reference_us)
}

fn main() {
    let mut args = env::args_os().skip(1);
    let dir = args.next().expect("expected the benchmark build directory");
    let dir = Path::new(&dir);
    let check = match args.next() {
        Some(flag) if flag == "--check" => true,
        None => false,
        Some(_) => panic!("expected --check"),
    };
    assert!(
        args.next().is_none(),
        "unexpected extra benchmark arguments"
    );
    let mut exceeded = 0;
    println!("workload\tlanguage\truns\tmedian_ms\tmin_ms\tmax_ms\tmedian_cpu_ms\tchecksum");
    for Workload {
        name: workload,
        runs,
        checksum,
        reference_us,
    } in WORKLOADS
    {
        let runtime = workload == "runtime";
        let measure_cpu = workload != "small";
        let mut cpu: [Vec<f64>; 3] = Default::default();
        let mut times: [Vec<Duration>; 3] = Default::default();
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
                assert_eq!(actual, checksum, "{workload}/{language}");
                if round > 0 {
                    times[index].push(elapsed);
                    if let Some(value) = cpu_time {
                        cpu[index].push(value);
                    }
                }
            }
        }
        if runtime {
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
        for (index, ((language, times), cpu)) in LANGUAGES
            .into_iter()
            .zip(&mut times)
            .zip(&mut cpu)
            .enumerate()
        {
            times.sort_unstable();
            cpu.sort_unstable_by(f64::total_cmp);
            let cpu_ms = cpu
                .get(runs / 2)
                .map_or_else(|| "-".into(), |value| format!("{value:.0}"));
            let median = times[runs / 2];
            println!(
                "{workload}\t{language}\t{runs}\t{:.3}\t{:.3}\t{:.3}\t{cpu_ms}\t{checksum}",
                ms(median),
                ms(times[0]),
                ms(times[runs - 1]),
            );
            let reference = reference_us[index];
            if check && over_budget(median, reference) {
                exceeded += 1;
                eprintln!(
                    "::error title=Arithmetic benchmark regression::{workload}/{language} median {:.6} ms exceeds {:.6} ms (reference {:.3} ms + 20%)",
                    ms(median),
                    ms(deadline(reference)),
                    reference as f64 / 1000.0,
                );
            }
        }
    }
    if exceeded != 0 {
        eprintln!("{exceeded} arithmetic benchmark budgets exceeded");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_the_exact_twenty_percent_ceiling_for_every_baseline() {
        for workload in WORKLOADS {
            for reference in workload.reference_us {
                let ceiling = deadline(reference);
                assert_eq!(ceiling.as_nanos() * 5, u128::from(reference) * 6000);
                assert!(!over_budget(ceiling, reference));
                assert!(!over_budget(ceiling - Duration::from_nanos(1), reference));
                assert!(over_budget(ceiling + Duration::from_nanos(1), reference));
            }
        }
    }
}
