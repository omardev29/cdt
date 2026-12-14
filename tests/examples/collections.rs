examples! {
    "collections/";
    fixed_array => ("9\n", ["[u8; 3]","9_u8"]);
    borrowed_slice => ("10\n3\n", ["&[i64]",".push("]);
    split_slice => ("12\n", ["split_at_mut_checked","checked_add"]);
    heterogeneous_array => ("true\n", ["downcast_ref::<bool>"]);
    enum_payload => ("Page 4\n", ["enum ","Page","match "]);
}

pub(super) fn paths() -> &'static [&'static str] {
    FILES
}
