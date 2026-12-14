use crate::support::{Case, Inputs, stderr};
use std::{
    io::Write,
    process::{Command, Stdio},
};

macro_rules! example {
    ($name:ident, $source:literal, $expected:literal) => {
        #[test]
        fn $name() {
            let mut input = Inputs::new(stringify!($name));
            let n = input.next(3, 70).to_string();
            input.expect(
                &$source.replace("$n", &n),
                true,
                &$expected.replace("$n", &n),
                0,
            );
        }
    };
}

example!(
    interpolates_values_left_to_right,
    "func show(n: int) -> int:\n\tprintln(n)\n\treturn n\nprintln(\"{show($n)} / {show(2)}\")\n",
    "$n\n2\n$n / 2\n"
);
example!(
    interpolates_nested_strings_and_literal_braces,
    "auto n = $n\nprintln(\"{{{n}}} {\"nested {true}\"}\")\n",
    "{$n} nested true\n"
);
example!(propagates_successful_output, "println($n)?\n", "$n\n");
example!(
    text_counts_utf8_bytes_and_scalars,
    "import std.text\nprintln(text.len_bytes(\"é∆\")); println(text.len_chars(\"é∆\")); println($n)\n",
    "5\n2\n$n\n"
);
example!(
    text_queries_and_find_use_byte_offsets,
    "import std.text\nprintln(text.starts_with(\"é∆x\", \"é\")); println(text.ends_with(\"é∆x\", \"∆x\"))\nmatch text.find(\"é∆$n\", \"$n\"):\n\tcase Some(offset: int):\n\t\tprintln(offset)\n\tcase None:\n\t\tprintln(0)\n",
    "true\ntrue\n5\n"
);
example!(
    find_returns_none_for_absence,
    "import std.text\nmatch text.find(\"∆$n\", \"missing\"):\n\tcase Some(_):\n\t\tprintln(0)\n\tcase None:\n\t\tprintln($n)\n",
    "$n\n"
);
example!(
    trim_borrows_unicode_text,
    "import std.text\nauto owner = String(\" \u{2003}$n\t\")\nauto trimmed = text.trim(owner)\nprintln(trimmed)\nowner.append(\"!\")\n",
    "$n\n"
);
example!(
    split_produces_borrowed_views,
    "import std.text\nauto source = String(\"é,$n,∆\")\nfor item: str in text.split(source, \",\"):\n\tprintln(item)\n",
    "é\n$n\n∆\n"
);
example!(
    stores_split_iterator_until_its_last_use,
    "import std.text\nauto source = String(\"$n|é\")\nauto separator = String(\"|\")\nauto pieces = text.split(source, separator)\nfor item: str in pieces:\n\tprintln(item)\nsource.append(\"!\")\n",
    "$n\né\n"
);
example!(
    parses_trimmed_numeric_strings,
    "import std.text\nprintln(text.parse_int(\"  +$n \")?); println(text.parse_float(\"$n.5\")?)\n",
    "$n\n$n.5\n"
);
example!(
    parse_errors_can_be_matched,
    "import std.text\nmatch text.parse_float(\"NaN\"):\n\tcase Ok(_):\n\t\tprintln(0)\n\tcase Err(failure: ParseError):\n\t\tprintln($n)\n",
    "$n\n"
);
example!(
    supports_math_with_contextual_width,
    "import std.math\nvar n: i16 = -$n\nprintln(math.abs(n)); println(math.min(n, 2)); println(math.max(n, 0)); println(math.clamp(n, 0, 100))\n",
    "$n\n-$n\n0\n0\n"
);
example!(
    offers_float_rounding_and_sqrt,
    "import std.math\nprintln(math.sqrt(49.0)); println(math.round(-2.5)); println(math.trunc(-2.9)); println(math.abs(-$n.5)); println(math.max(-1.5, -2.5))\n",
    "7\n-3\n-2\n$n.5\n-1.5\n"
);
example!(
    checked_math_returns_success_and_typed_failure,
    "import std.math\nvar a: i16 = $n\nprintln(math.checked_add(a, 0)?); println(math.checked_mul(a, 1)?); println(math.checked_div(a, 1)?)\ntry:\n\tauto broken = math.checked_div(a, 0)?\ncatch error: MathError:\n\tprintln(error)\n",
    "$n\n$n\n$n\ninteger divisor is zero\n"
);
example!(
    checked_arithmetic_detects_overflow,
    "import std.math\nvar n: u8 = 255\nmatch math.checked_add(n, 1):\n\tcase Ok(_):\n\t\tprintln(0)\n\tcase Err(error: MathError):\n\t\tprintln($n)\n",
    "$n\n"
);
example!(
    reads_and_writes_utf8_files_through_native_paths,
    "import std.fs\nauto path = fs.Path.new(\"file.txt\")\nfs.write_text(path, \"é$n\")?\nprintln(fs.read_text(path)?); println(fs.exists(path)?)\n",
    "é$n\ntrue\n"
);
example!(
    file_existence_does_not_require_creating_a_file,
    "import std.fs\nprintln(fs.exists(\"missing.txt\")?); println($n)\n",
    "false\n$n\n"
);
example!(
    byte_io_returns_owned_typed_vectors,
    "import std.fs\nfs.write_bytes(\"opaque.bin\", [$n, 255, 0])?\nauto data = fs.read_bytes(\"opaque.bin\")?\nprintln(data[0]); println(data[1]); println(len(data))\n",
    "$n\n255\n3\n"
);
example!(
    reports_bad_utf8_without_corrupting_byte_files,
    "import std.fs\nfs.write_bytes(\"opaque.bin\", [255])?\ntry:\n\tprintln(fs.read_text(\"opaque.bin\")?)\ncatch error: FileError:\n\tprintln(error)\nprintln(fs.read_bytes(\"opaque.bin\")?[0]); println($n)\n",
    "file contents are not UTF-8\n255\n$n\n"
);
example!(
    owned_file_handles_stream_bounded_binary_reads,
    "import std.fs\nauto out = fs.open(\"pipe.bin\", \"w\")?\nprintln(out.write([$n, 0])?)\nauto input_file = fs.open(\"pipe.bin\", \"r\")?\nauto first = input_file.read(1)?\nprintln(first[0]); println(len(input_file.read(0)?)); println(len(input_file.read(2)?))\n",
    "2\n$n\n0\n1\n"
);
example!(
    file_io_uses_typed_result_annotations,
    "import std.fs\nvar response: Result[Array[u8], FileError] = fs.read_bytes(\"absent.bin\")\nmatch response:\n\tcase Ok(_):\n\t\tprintln(0)\n\tcase Err(error: FileError):\n\t\tprintln($n)\n",
    "$n\n"
);
example!(
    supports_standard_module_imports_and_aliases,
    "import std.fs\nimport std.text as text\nimport std.fs.write_text as save\nsave(\"a.txt\", \"$n\")?\nprintln(text.ends_with(fs.read_text(\"a.txt\")?, \"$n\"))\n",
    "true\n"
);
example!(
    exposes_distinct_monotonic_and_wall_clocks,
    "import std.time\nauto before = time.monotonic_now()\nauto after = time.monotonic_now()\nprintln(after >= before); println(time.wall_now() > 0); println($n)\n",
    "true\ntrue\n$n\n"
);
example!(
    random_defaults_stay_on_the_documented_integer_grid,
    "auto value = random()\nprintln(value == 0 or value == 1)\nprintln(random($n, $n))\n",
    "true\n$n\n"
);
example!(
    random_handles_normalized_bounds_and_steps,
    "auto value = random(15, 1, -3)\nprintln(value >= 1 and value <= 15 and (value - 1) % 3 == 0)\nprintln(random($n, $n, 0))\n",
    "true\n$n\n"
);
example!(
    random_float_uses_integral_steps_in_interval_units,
    "auto value = random(1.0, 15.0, 3)\nprintln(value == 1.0 or value == 4.0 or value == 7.0 or value == 10.0 or value == 13.0)\nprintln($n)\n",
    "true\n$n\n"
);
example!(
    try_random_rejects_nonfinite_bounds,
    "import std.random\ntry:\n\tauto value = random.try_random(0.0 / 0.0)?\ncatch error: RandomError:\n\tprintln($n)\n",
    "$n\n"
);
example!(
    seeded_generators_replay_across_multiple_draws,
    "import std.random\nauto a = random.Rng.seeded($n)\nauto b = random.Rng.seeded($n)\nprintln(a.random(0, 100) == b.random(0, 100))\nprintln(a.try_random(1.0, 3.0)? == b.try_random(1.0, 3.0)?)\n",
    "true\ntrue\n"
);

#[test]
fn prompts_before_reading_typed_console_input() {
    let n = Inputs::new("interactive_input").next(3, 70);
    let case = Case::new(
        "auto answer = input(\"number? \", int)?\nprintln(answer)\nprintln(input(\"name? \", String)?)\n",
    );
    let built = case.cdt(&["--script", "--release", "program.cdt", "-o", "program"]);
    assert!(built.status.success(), "{}", stderr(&built));
    let mut child = Command::new(case.path("program"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    write!(child.stdin.take().unwrap(), " +{n} \r\nMariá\n").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(
        output.stdout,
        format!("number? {n}\nname? Mariá\n").as_bytes()
    );
}

example!(
    imports_root_and_dotted_wildcard_as_namespaces,
    "import std.*\nprintln(std.math.abs(-$n))\nprintln(std.text.starts_with(\"hello\", \"he\"))\n",
    "$n\ntrue\n"
);
example!(
    imports_root_namespace_without_a_wildcard,
    "import std\nprintln(std.math.abs(-$n))\n",
    "$n\n"
);
example!(
    sleeps_for_fractional_seconds_on_the_calling_thread,
    "import std.time\nauto before = time.monotonic_now()\ntime.sleep(0)?\ntime.sleep(convert($n, float)? / 10000.0)?\nprintln(time.monotonic_now() - before >= $n * 100000)\n",
    "true\n"
);
example!(
    handles_out_of_range_sleep_as_a_typed_error,
    "import std.time\ntry:\n\ttime.sleep(-$n)?\ncatch error: TimeError:\n\tprintln($n)\n",
    "$n\n"
);

example!(
    imports_a_standard_submodule_wildcard_as_its_own_namespace,
    "import std.math.*\nprintln(math.abs(-$n))\nprintln(math.checked_add($n, 2)? - 2)\n",
    "$n\n$n\n"
);
