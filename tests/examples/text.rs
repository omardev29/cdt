examples! {
    "text/";
    interpolation => ("Total: 36\n", ["write!(&mut cdt_text",".push_str("]);
    literal_braces => ("edition = {2027}\n", ["write!(&mut cdt_text"]);
    owned_text_view => ("Draft\nDraft ready\n", [".as_str()",".push_str(", "String::from(v_draft_"]);
}

pub(super) fn paths() -> &'static [&'static str] {
    FILES
}
