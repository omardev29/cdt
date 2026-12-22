use crate::support::{Case, Inputs, stderr};

#[test]
fn uses_typed_truthiness_and_preserves_short_circuiting() {
    let n = Inputs::new("truthiness").next(2, 30);
    let case = Case::new(&format!(
        "func checked() -> int:\n\tprintln(\"evaluated\")\n\treturn {n}\n\
         func main() -> void:\n\
         \tif -{n}:\n\t\tprintln(\"negative\")\n\
         \telif checked():\n\t\tprintln(\"positive\")\n\
         \tvar values: Array[int] = []\n\tprintln(not values)\n\
         \tvalues.push({n})\n\
         \tauto remaining = 1\n\twhile remaining and values and \"text\":\n\t\tprintln(values[0])\n\t\tremaining -= 1\n\
         \tprintln(-{n} and checked()); println(\"text\" or checked())\n\
         \tprintln(not \"\"); println(1 if [1] else 0)\n\
         \tvar saved: String = \"saved\"\n\tprintln(saved and true); println(saved)\n\
         \tvar fixed: [int; 0] = []\n\tprintln(not fixed)\n\
         \tprintln(not (0.0 / 0.0)); println(not -0.0); println(not 0.5)\n"
    ));
    for profile in ["-O0", "-O3"] {
        let run = case.build_and_run_at(false, profile);
        assert!(run.status.success(), "{}", stderr(&run));
        assert_eq!(
            String::from_utf8_lossy(&run.stdout),
            format!(
                "negative\ntrue\n{n}\nevaluated\ntrue\ntrue\ntrue\n1\ntrue\nsaved\ntrue\nfalse\ntrue\nfalse\n"
            )
        );
    }
}

#[test]
fn schedule_waits_for_a_tick_and_rejects_bad_intervals() {
    let n = Inputs::new("schedule").next(1, 5);
    let case = Case::new(&format!(
        "import std.schedule\nfunc main() -> void:\n\
         \ttry:\n\t\tauto never = schedule.every(-{n})?\n\
         \tcatch error: ScheduleError:\n\t\tprintln(\"invalid\")\n\
         \tauto timer = schedule.every(0.001)?\n\tvar left: int = {n}\n\
         \twhile left:\n\t\tschedule.wait(timer)\n\t\tleft -= 1\n\
         \tauto slow = schedule.every(86400)?\n\tprintln(schedule.pending(slow))\n\tprintln(left)\n"
    ));
    let run = case.build_and_run(false);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(run.stdout, b"invalid\nfalse\n0\n");
}

#[test]
fn watchsys_tracks_changes_and_advances_its_snapshot() {
    let n = Inputs::new("watched_file").next(1, 1000);
    let case = Case::new(&format!(
        "import std.fs\nimport std.watchsys\nfunc main() -> void:\n\
         \tauto watcher = watchsys.watch(\"change-{n}.txt\")?\n\
         \tauto absent = watchsys.poll(watcher)?\n\tprintln(not absent)\n\
         \tfs.write_text(\"change-{n}.txt\", \"first\")?\n\
         \tfor event: WatchEvent in watchsys.poll(watcher)?:\n\t\tprintln(watchsys.kind(event))\n\
         \tfs.write_text(\"change-{n}.txt\", \"a longer second value\")?\n\
         \tfor event: WatchEvent in watchsys.poll(watcher)?:\n\t\tprintln(watchsys.kind(event))\n\
         \t\tauto filename = watchsys.path(event)\n\t\tprintln(not not filename)\n\
         \tauto unchanged = watchsys.poll(watcher)?\n\tprintln(not unchanged)\n"
    ));
    let run = case.build_and_run(false);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(run.stdout, b"true\ncreated\nmodified\ntrue\ntrue\n");
}

#[test]
fn planner_skips_missed_jobs_without_state_and_waits_for_the_next_id() {
    let n = Inputs::new("cron_planner").next(2, 500);
    let case = Case::new(&format!(
        "import std.schedule\nfunc main() -> void:\n\
         \tauto planner = schedule.planner()?\n\
         \tauto past = schedule.timestamp(\"2020-01-01T10:00:00Z\")?\n\
         \tschedule.add_once(planner, \"past\", past)?\n\
         \tmatch schedule.take(planner)?:\n\t\tcase Some(job: String):\n\t\t\tprintln(job)\n\t\tcase None:\n\t\t\tprintln(\"idle\")\n\
         \tschedule.add_cron(planner, \"calendar\", \"0,15,30,45 0 * * 1-5\", \"Europe/Madrid\")?\n\
         \tauto timer = schedule.planner()?\n\tschedule.add_interval(timer, \"tick-{n}\", 1)?\n\
         \tmatch schedule.next(timer)?:\n\t\tcase Some(job: String):\n\t\t\tprintln(job)\n\t\tcase None:\n\t\t\tprintln(\"no job\")\n\
         \tprintln(schedule.tz_version())\n"
    ));
    let run = case.build_and_run(false);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(run.stdout, format!("idle\ntick-{n}\n2026c\n").as_bytes());
}

#[test]
fn native_threads_join_return_values_and_wait_on_scope_exit() {
    let n = Inputs::new("native_thread").next(2, 1_000);
    let case = Case::new(&format!(
        "import std.thread\nfunc calculate(n: int, label: String) -> int:\n\tprintln(label)\n\treturn n * 2\n\
         func main() -> void:\n\tauto job = thread.spawn(calculate, {n}, String(\"joined\"))\n\tprintln(thread.join(job))\n\
         \tif true:\n\t\tauto pending = thread.spawn(calculate, {n}, String(\"scope\"))\n\tprintln(\"finished\")\n"
    ));
    let run = case.build_and_run(false);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(
        run.stdout,
        format!("joined\n{}\nscope\nfinished\n", n * 2).as_bytes()
    );
}

#[test]
fn joining_routes_worker_errors_to_the_callers_handler() {
    let case = Case::new(
        "import std.thread\nfunc failing() -> int:\n\tthrow 17\nfunc main() -> void:\n\tauto worker = thread.spawn(failing)\n\ttry:\n\t\tprintln(thread.join(worker))\n\tcatch code: int:\n\t\tprintln(code)\n",
    );
    let run = case.build_and_run(false);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(run.stdout, b"17\n");
}

#[test]
fn coroutines_suspend_and_return_through_a_synchronous_entry_point() {
    let n = Inputs::new("async_task").next(2, 1_000);
    let case = Case::new(&format!(
        "import std.task\nasync func one(n: int) -> int:\n\tawait task.yield_now()\n\treturn n + 1\n\
         async func two(n: int) -> int:\n\tauto result = await one(n)\n\treturn await one(result)\n\
         func main() -> void:\n\tprintln(task.run(two({n})))\n"
    ));
    let run = case.build_and_run(false);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(run.stdout, format!("{}\n", n + 2).as_bytes());
}

#[test]
fn negative_numbers_continue_until_zero_and_short_circuit() {
    let n = Inputs::new("negative_truth").next(2, 20);
    let case = Case::new(&format!(
        "func probe() -> bool:\n\tprintln(\"unexpected\")\n\treturn false\nfunc main() -> void:\n\tauto x = -{n}\n\twhile x:\n\t\tx += 1\n\tprintln(x)\n\tprintln(-{n} or probe())\n\tprintln(1 if -{n}.25 else 2)\n\tprintln(not -{n}.0)\n\tprintln(not 0)\n\tprintln(not -0.0)\n"
    ));
    for opt in ["-O0", "-O3"] {
        let out = case.build_and_run_at(false, opt);
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(out.stdout, b"0\ntrue\n1\nfalse\ntrue\ntrue\n");
    }
}
