examples! {
    "text/";
    interpolation => ("Total: 36\n", ["write!(&mut cdt_text",".push_str("]);
    literal_braces => ("edition = {2027}\n", ["write!(&mut cdt_text"]);
    trim_view => ("delta\n", ["cdelta_std::text::trim"]);
    split_fields => ("apples\npears\nplums\n", ["cdelta_std::text::split","for ", "String::from"]);
    prefix_and_suffix => ("true\ntrue\n", ["cdelta_std::text::starts_with","cdelta_std::text::ends_with"]);
    find_offset => ("5\n", ["cdelta_std::text::find","Some("]);
    utf8_lengths => ("4\n5\n", ["cdelta_std::text::len_chars","cdelta_std::text::len_bytes"]);
    parse_numbers => ("12\n2.5\n", ["cdelta_std::text::parse_int","cdelta_std::text::parse_float"]);
    parse_failure => ("Enter a decimal integer\n", ["cdelta_std::text::parse_int","Err("]);
    owned_text_view => ("Draft\nDraft ready\n", [".as_str()",".push_str(", "String::from(v_draft_"]);
}

pub(super) fn paths() -> &'static [&'static str] {
    FILES
}
