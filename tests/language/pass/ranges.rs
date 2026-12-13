use crate::support::Inputs;

#[test]
fn infers_mutable_locals_from_scalars_and_checked_expressions() {
    let mut inputs = Inputs::new("auto_scalars");
    let (a, b) = (inputs.next(-100, 100), inputs.next(1, 25));
    inputs.expect(
        &format!("func main() -> void:\n\tauto total = {a}\n\ttotal += {b}\n\tauto decimal = {b}.5\n\tauto yes = true\n\tauto label = \"item {a}\"\n\tauto small = convert({b}, u8)?\n\tprintln(total); println(decimal); println(yes); println(label); println(small)\n"),
        false, &format!("{}\n{b}.5\ntrue\nitem {a}\n{b}\n", a + b), 0,
    );
}

#[test]
fn infers_an_existing_numeric_width() {
    let mut inputs = Inputs::new("auto_width");
    let a = inputs.next(1, 99);
    inputs.expect(
        &format!("var small: u8 = {a}\nauto second = small + 2\nvar also_small: u8 = second\nprintln(also_small)\n"),
        true, &format!("{}\n", a + 2), 0,
    );
}

#[test]
fn supplies_default_start_and_step_and_accepts_a_trailing_comma() {
    let mut inputs = Inputs::new("range_defaults");
    let stop = inputs.next(2, 20);
    let start = inputs.next(-12, 0);
    inputs.expect(
        &format!("auto sum = 0\nfor i in range({stop},):\n\tsum += i\nfor i: int in range({start}, {stop}):\n\tsum += i\nprintln(sum)\n"),
        true,
        &format!("{}\n", (0..stop).chain(start..stop).sum::<i64>()),
        0,
    );
}

#[test]
fn counts_down_and_can_iterate_a_range_again() {
    let mut inputs = Inputs::new("range_countdown");
    let start = inputs.next(5, 35);
    let stop = inputs.next(-25, 4);
    let step = inputs.next(1, 7);
    let expected: Vec<_> = (stop + 1..=start).rev().step_by(step as usize).collect();
    let mut stdout = expected
        .iter()
        .map(|n| format!("{n}\n"))
        .collect::<String>();
    stdout.push_str(&format!("{}\n", expected.iter().sum::<i64>()));
    inputs.expect(
        &format!("var countdown: Range = range({start}, {stop}, -{step})\nfor n in countdown:\n\tprintln(n)\nauto total = 0\nfor n in countdown:\n\ttotal += n\nprintln(total)\n"),
        true, &stdout, 0,
    );
}

#[test]
fn inspects_a_range_as_a_sequence() {
    let mut inputs = Inputs::new("range_sequence");
    let start = inputs.next(-30, 30);
    let step = inputs.next(2, 8);
    let count = inputs.next(2, 9);
    let last = start + step * (count - 1);
    let stop = last + 1;
    inputs.expect(
        &format!("auto numbers = range({start}, {stop}, {step})\nprintln(numbers.start); println(numbers.stop); println(numbers.step)\nprintln(len(numbers)); println(numbers[0]); println(numbers[-1]); println(numbers.index({last}))\nprintln(numbers.count({last})); println(numbers.count({stop}))\nprintln({last} in numbers); println({stop} not in numbers)\nprintln(numbers == range({start}, {}, {step}))\nprintln(numbers != range({start}, {last}, {step}))\n", last + step),
        true,
        &format!("{start}\n{stop}\n{step}\n{count}\n{start}\n{last}\n{}\n1\n0\ntrue\ntrue\ntrue\ntrue\n", count - 1),
        0,
    );
}

#[test]
fn treats_direction_mismatches_and_equal_bounds_as_empty() {
    let mut inputs = Inputs::new("range_empty");
    let a = inputs.next(-30, 0);
    let b = inputs.next(1, 30);
    inputs.expect(
        &format!("auto empty = range({a}, {b}, -1)\nfor i in empty:\n\tprintln(i)\nfor i in range({b}, {a}):\n\tprintln(i)\nprintln(len(empty)); println(empty == range({a}, {a})); println(range(-1) == empty)\n"),
        true, "0\ntrue\ntrue\n", 0,
    );
}

#[test]
fn iterates_near_int_boundaries_without_wrapping() {
    let mut inputs = Inputs::new("range_boundaries");
    let offset = inputs.next(1, 50);
    let bound = offset + 1;
    let high = i64::MAX - offset;
    let low = i64::MIN + offset;
    inputs.expect(
        &format!("for i in range({high}, {}, {bound}):\n\tprintln(i)\nfor i in range({low}, {}, -{bound}):\n\tprintln(i)\nprintln(range({}, {}, 1)[-1])\n", i64::MAX, i64::MIN, i64::MIN, i64::MAX),
        true, &format!("{high}\n{low}\n{}\n", i64::MAX - 1), 0,
    );
}

#[test]
fn slices_forward_and_backward_as_lazy_ranges() {
    let mut inputs = Inputs::new("range_slicing");
    let start = inputs.next(-20, 20);
    let count = inputs.next(4, 12);
    let stride = inputs.next(2, 4);
    let items: Vec<_> = (start..start + count).collect();
    let forward = items[1..items.len() - 1]
        .iter()
        .step_by(stride as usize)
        .sum::<i64>();
    let backward = items.iter().rev().step_by(stride as usize).sum::<i64>();
    inputs.expect(
        &format!("auto seq = range({start}, {})\nauto sum = 0\nfor i in seq[1:-1:{stride}]:\n\tsum += i\nprintln(sum)\nsum = 0\nfor i in seq[\n\t::-{stride}\n]:\n\tsum += i\nprintln(sum)\nprintln(seq[:] == seq)\n", start + count),
        true,
        &format!("{forward}\n{backward}\ntrue\n"),
        0,
    );
}

#[test]
fn can_leave_an_extremely_large_range_after_its_first_item() {
    let mut inputs = Inputs::new("range_early_break");
    let offset = inputs.next(1, 100);
    let start = i64::MIN + offset;
    inputs.expect(
        &format!("for i in range({start}, {}):\n\tprintln(i)\n\tbreak\nif false:\n\trange({offset}, 0, 0)\n", i64::MAX),
        true,
        &format!("{start}\n"),
        0,
    );
}
