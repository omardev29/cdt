examples! {
    "services/";
    rounding => ("-3\n-2\n6.5\n", [".round()",".trunc()",".abs()"]);
    numeric_bounds => ("100\n130\n100\n", [".min(",".max(",".clamp("]);
    distance => ("5\n", [".sqrt()","f64"]);
    checked_arithmetic => ("counter full\n", ["cdelta_std::math::checked_add","Err("]);
    checked_division => ("144\nCannot divide by zero\n", ["cdelta_std::math::checked_mul","cdelta_std::math::checked_div"]);
    constexpr_power => ("64\n", ["64_i64"]);
    wall_and_monotonic_time => ("true\ntrue\n", ["cdelta_std::time::monotonic_now","cdelta_std::time::wall_now"]);
    sleep => ("Timer complete\n", ["cdelta_std::time::sleep"]);
    random_interval => ("true\n", ["cdelta_std::random::integer"]);
    random_grid => ("true\n", ["cdelta_std::random::float"]);
    seeded_random => ("true\n", ["cdelta_std::random::Rng::seeded",".integer("]);
}

pub(super) fn paths() -> &'static [&'static str] {
    FILES
}
