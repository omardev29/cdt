examples! {
    "collections/";
    dynamic_array => ("3\n14\n", ["Vec<i64>",".push("]);
    array_pop => ("42\n", [".pop()","Some("]);
    fixed_array => ("9\n", ["[u8; 3]","9_u8"]);
    borrowed_slice => ("10\n3\n", ["&[i64]",".push("]);
    split_slice => ("12\n", ["split_at_mut_checked","checked_add"]);
    dictionary_entries => ("tea: 3\nrice: 4\n", ["Dictionary<String, i64>",".items()"]);
    dictionary_lookup => ("unknown code\n", [".get(","Dictionary<String, i64>"]);
    heterogeneous_array => ("true\n", ["downcast_ref::<bool>"]);
    enum_payload => ("Page 4\n", ["enum ","Page","match "]);
    range_slice => ("3\n6\n", ["cdelta_std::range::Range::new",".slice("]);
}

pub(super) fn paths() -> &'static [&'static str] {
    FILES
}
