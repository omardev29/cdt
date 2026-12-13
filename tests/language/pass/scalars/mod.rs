use crate::support::Inputs;

fn generated(
    name: &str,
    program: impl FnOnce(i64, i64) -> String,
    expected: impl FnOnce(i64, i64) -> String,
) {
    let mut inputs = Inputs::new(name);
    let a = inputs.next(1, 20);
    let b = inputs.next(1, 10);
    inputs.expect(&program(a, b), true, &format!("{}\n", expected(a, b)), 0);
}

macro_rules! test_cases {
    ($($name:ident => ($program:expr, $expected:expr);)+) => {
        $(
            #[test]
            fn $name() {
                generated(stringify!($name), $program, $expected);
            }
        )+
    };
}

test_cases! {
    accepts_i8_minimum_and_contextual_addition => (
        |a, _| format!("var n: i8 = -128\nprintln(n + {a})\n"),
        |a, _| (-128 + a).to_string()
    );
    keeps_u64_values_above_signed_maximum => (
        |a, _| format!("var n: u64 = 18446744073709551615\nprintln(n - {a})\n"),
        |a, _| (u64::MAX - a as u64).to_string()
    );
    widens_signed_integers_with_as => (
        |a, _| format!("var n: i16 = -{a}\nprintln(n as int)\n"),
        |a, _| (-a).to_string()
    );
    widens_small_unsigned_values_to_signed => (
        |a, _| format!("var n: u16 = {a}\nvar m: i32 = n as i32\nprintln(m * 2)\n"),
        |a, _| (a * 2).to_string()
    );
    converts_an_entire_integer_type_losslessly_to_float => (
        |a, _| format!("var n: u32 = {a}\nprintln(n as float)\n"),
        |a, _| a.to_string()
    );
    widens_an_f32_to_float => (
        |a, _| format!("var n: f32 = {a}.25\nprintln(n as float)\n"),
        |a, _| format!("{a}.25")
    );
    converts_a_whole_float_to_integer => (
        |a, _| format!("var n: float = -{a}.0\nprintln(convert(n, i16)?)\n"),
        |a, _| (-a).to_string()
    );
    checks_narrowing_to_i8_at_runtime => (
        |a, _| format!("var n: int = -{a}\nprintln(convert(n, i8)?)\n"),
        |a, _| (-a).to_string()
    );
    checks_exact_integer_to_float_conversion => (
        |a, _| format!("var n: int = {a}\nprintln(convert(n, f32)?)\n"),
        |a, _| a.to_string()
    );
    accepts_exact_large_u64_to_float_conversion => (
        |a, _| format!("var exponent: u8 = {}\nvar value: u64 = 2 ** exponent\nprintln(convert(value, float)?)\n", a + 40),
        |a, _| (2f64.powi((a + 40) as i32)).to_string()
    );
    executes_the_selected_conditional_expression => (
        |a, b| format!("println({a} if {a} > {b} else {b})\n"),
        |a, b| a.max(b).to_string()
    );
    associates_nested_conditionals_on_the_right => (
        |a,b| format!("println(0 if false else {a} if {b} < 6 else {b})\n"),
        |a,b| if b < 6 { a } else { b }.to_string()
    );
    iterates_a_half_open_range => (
        |a,b| format!("var sum: int = 0\nfor i: int in {a}..{}:\n\tsum += i\nprintln(sum)\n", a + b),
        |a,b| (a..a+b).sum::<i64>().to_string()
    );
    ignores_a_descending_range => (
        |a,b| format!("var total: int = {a}\nfor i: int in {}..{a}:\n\ttotal = total + i\nprintln(total)\n", a + b),
        |a,_| a.to_string()
    );
    continues_the_current_range_iteration => (
        |a,b| format!("var sum: int = 0\nfor i: int in 0..{}:\n\tif i % 2 == 0:\n\t\tcontinue\n\tsum += i\nprintln(sum)\n", a + b),
        |a,b| (0..a+b).filter(|i| i%2!=0).sum::<i64>().to_string()
    );
    breaks_the_innermost_loop => (
        |a,b| format!("var sum: int = 0\nfor i: int in 0..{b}:\n\twhile true:\n\t\tsum += {a}\n\t\tbreak\nprintln(sum)\n"),
        |a,b| (a*b).to_string()
    );
    retains_checked_arithmetic_only_in_reachable_loop_statements => (
        |a,_| format!("while true:\n\tbreak\n\tprintln(1 / 0)\nprintln({a})\n"),
        |a,_| a.to_string()
    );
    performs_compound_arithmetic_in_source_order => (
        |a,b| format!("var n: int = {a}\nn += {b}; n *= 2; n -= {b}; n /= 2; n %= 7\nprintln(n)\n"),
        |a,b| (((a+b)*2-b)/2%7).to_string()
    );
    performs_bitwise_and_on_a_fixed_width => (
        |a,b| format!("var bits: u8 = {a}\nbits &= {b}\nprintln(bits)\n"),
        |a,b| (a&b).to_string()
    );
    performs_bitwise_or_and_xor => (
        |a,b| format!("var bits: u8 = {a}\nbits |= {b}\nbits ^= 8\nprintln(bits)\n"),
        |a,b| ((a|b)^8).to_string()
    );
    complements_only_the_bits_of_the_operand => (
        |a,_| format!("var bits: u8 = {a}\nprintln(~bits)\n"),
        |a,_| (!(a as u8)).to_string()
    );
    truncates_high_bits_on_left_shift => (
        |a,b| format!("var bits: u8 = {}\nbits <<= {}\nprintln(bits)\n", a+120,b%7+1),
        |a,b| (((a+120) as u8) << (b%7+1)).to_string()
    );
    sign_extends_signed_right_shifts => (
        |a,b| format!("var bits: i8 = -{a}\nprintln(bits >> {})\n",b%7+1),
        |a,b| (-(a as i8) >> (b%7+1)).to_string()
    );
    zero_fills_unsigned_right_shifts => (
        |a,b| format!("var bits: u8 = {}\nbits >>= {}\nprintln(bits)\n", a+140,b%7+1),
        |a,b| ((a+140) as u8 >> (b%7+1)).to_string()
    );
    parses_float_exponents_and_evaluates_float_arithmetic => (
        |a,b| format!("var value: float = {a}e1\nprintln(value + {b}.5)\n"),
        |a,b| format!("{}.5",10*a+b)
    );
    associates_power_to_the_right => (
        |a,b| format!("println({} ** 2 ** {})\n",a%3+2,b%2+1),
        |a,b| (a%3+2).pow(2_u32.pow((b%2+1) as u32)).to_string()
    );
    applies_unary_minus_after_power => (
        |a,_| format!("println(-{a} ** 2)\n"),
        |a,_| (-a.pow(2)).to_string()
    );
    raises_integer_values_to_separately_typed_exponents => (
        |a,b| format!("var n: i32 = {a}\nvar power: u8 = {}\nprintln(n ** power)\n",b%4),
        |a,b| a.pow((b%4) as u32).to_string()
    );
    raises_float_values_to_integer_exponents => (
        |a,_| format!("var n: f32 = {a}.5\nprintln(n ** 2)\n"),
        |a,_| ((a as f32+0.5).powi(2)).to_string()
    );
    raises_float_values_to_fractional_exponents => (
        |a,_| format!("var n: float = {}.0\nprintln(n ** 0.5)\n",a*a),
        |a,_| a.to_string()
    );
    short_circuits_nor_without_resolving_its_right_operand => (
        |a,_| format!("println(true nor name_{a})\n"),
        |_,_| "false".into()
    );
    evaluates_xor_and_xnor_with_two_boolean_operands => (
        |a,b| format!("print({a} < 11 xor {b} < 6); print(\":\"); println({a} < 11 xnor {b} < 6)\n"),
        |a,b| format!("{}:{}", (a<11)!=(b<6),(a<11)==(b<6))
    );
    computes_constexpr_values_through_a_hygienic_macro => (
        |a,b| format!("#define TWICE(x) = x + x\nconstexpr value: int = TWICE({a}) + {b}\nprintln(value)\n"),
        |a,b| (2*a+b).to_string()
    );
    folds_f32_arithmetic_in_constexpr => (
        |a,b| format!("constexpr value: f32 = {a}.5 + {b}.25\nprintln(value)\n"),
        |a,b| format!("{}.75",a+b)
    );
    folds_checked_numeric_conversion_when_required_statically => (
        |a,b| format!("constexpr value: i8 = convert({a} + {b}, i8)?\nprintln(value)\n"),
        |a,b| (a+b).to_string()
    );
    chooses_only_the_required_constexpr_branch => (
        |a,_| format!("constexpr value: int = {a} if true else 1 / 0\nprintln(value)\n"),
        |a,_| a.to_string()
    );
}
