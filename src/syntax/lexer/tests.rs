use super::*;

#[test]
fn ignores_comments_and_blank_lines_for_indentation() {
    let source = "if true:\n\t/* hidden\n*/\n\tprintln(\"//\"); // end\nprintln(0)\n";
    let tokens = lex(source).unwrap();
    assert_eq!(tokens.iter().filter(|t| t.kind == Kind::Indent).count(), 1);
    assert_eq!(tokens.iter().filter(|t| t.kind == Kind::Dedent).count(), 1);
    assert!(tokens.iter().any(|t| t.kind == Kind::Text("//".into())));
}

#[test]
fn checks_integer_spelling() {
    for source in ["16", "1_6", "0x10", "0b1_0000", "0o20"] {
        assert_eq!(lex(source).unwrap()[0].kind, Kind::Integer(16));
    }
    for source in ["0x", "0b2", "1__6", "5_"] {
        assert!(lex(source).is_err(), "{source}");
    }
}

#[test]
fn checks_string_spelling_and_indentation() {
    for source in [
        "\"unfinished",
        "/* unfinished",
        "\"value}\"",
        " println(0)",
        "\t\tprintln(0)",
    ] {
        assert!(lex(source).is_err(), "{source}");
    }
    assert_eq!(
        lex("\"{{value}}\\n\"").unwrap()[0].kind,
        Kind::Text("{value}\n".into())
    );
    assert_eq!(
        lex("\"{value}\"").unwrap()[0].kind,
        Kind::Interpolated(vec![Part::Hole {
            offset: 2,
            source: "value".into()
        }])
    );
}
