examples! {
    "functions/";
    named_arguments => ("21\n", ["fn ","checked_mul"]);
    default_arguments => ("12\n18\n", ["checked_mul","3_i64"]);
    variadic_sum => ("27\n", ["&[i64]","checked_add"]);
    recursion => ("120\n", ["checked_sub","checked_mul"]);
    generic_identity => ("true\n42\n", ["42_u8","true"]);
    generic_bound => ("22\n", ["i16","checked_add"]);
    inferred_borrow => ("Field notes\nField notes\n", ["&String"]);
    inferred_mutation => ("Done.\n", ["&mut String","push_str"]);
    typed_error => ("Rejected: zero\n", ["Err(","Result<"]);
}

pub(super) fn paths() -> &'static [&'static str] {
    FILES
}
