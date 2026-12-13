examples! {
    "basics/";
    typed_locals => ("24\n", ["i16","checked_mul"]);
    literals => ("63\n1008\n", ["255_u8","63_u8"]);
    compound_update => ("14\n", ["checked_add","checked_div"]);
    conditional => ("half full\n", ["else","\"half full\""]);
    boolean_logic => ("true\ntrue\n", ["&&","v_suspended"]);
    bit_flags => ("true\n", ["v_permissions"," & "]);
    while_loop => ("3\n2\n1\n", ["while","checked_sub"]);
    half_open_range => ("10\n", ["..","checked_add"]);
    reverse_range => ("5\n3\n1\n", ["cdelta_std::range::Range::new"]);
    platform_branch => ("Unix\n", ["\"Unix\""]);
}

pub(super) fn paths() -> &'static [&'static str] {
    FILES
}
