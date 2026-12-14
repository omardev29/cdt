use super::*;

const PARAMETERS: &[Parameter] = &[
    Parameter {
        name: "name",
        option: false,
        flag: false,
        repeat: false,
        kind: "str",
        short: None,
        help: "",
        env: "",
    },
    Parameter {
        name: "count",
        option: true,
        flag: false,
        repeat: false,
        kind: "int",
        short: Some('n'),
        help: "",
        env: "APP_COUNT",
    },
    Parameter {
        name: "loud",
        option: true,
        flag: true,
        repeat: false,
        kind: "bool",
        short: None,
        help: "",
        env: "",
    },
    Parameter {
        name: "tag",
        option: true,
        flag: false,
        repeat: true,
        kind: "str",
        short: None,
        help: "",
        env: "APP_TAGS",
    },
];
const DIRECT: &[Command] = &[Command {
    name: "",
    help: "",
    parameters: PARAMETERS,
}];
const SUBCOMMANDS: &[Command] = &[Command {
    name: "say",
    help: "Say hello",
    parameters: PARAMETERS,
}];

#[test]
fn supports_help_aliases_and_argument_separator() {
    let none = |_: &str| Ok(None);
    assert!(matches!(
        parse(["-h"].map(Into::into), SUBCOMMANDS, none),
        Ok(Invocation::Help(None))
    ));
    assert!(matches!(
        parse(["say", "--help"].map(Into::into), SUBCOMMANDS, none),
        Ok(Invocation::Help(Some(0)))
    ));
    let Ok(Invocation::Run(0, args)) = parse(
        ["say", "--loud=false", "-n", "3", "--", "--help"].map(Into::into),
        SUBCOMMANDS,
        none,
    ) else {
        panic!("expected an invocation")
    };
    assert_eq!(args, [vec!["--help"], vec!["3"], vec!["false"], vec![]]);
}

#[test]
fn checks_missing_duplicate_and_invalid_values() {
    for args in [
        &["--count"][..],
        &["--count=3", "--count=4", "ok"],
        &["--other", "ok"],
        &[],
    ] {
        assert!(parse(args.iter().map(OsString::from), DIRECT, |_| Ok(None)).is_err());
    }
    assert!(parse_f64("value", "float", "NaN").is_err());
    assert!(parse_value::<u8>("count", "u8", "256").is_err());
}

#[test]
fn resolves_repeated_options_and_checks_config_sections() {
    let Ok(Invocation::Run(0, args)) = parse(
        ["say", "hello", "--tag=a", "--tag=b"].map(Into::into),
        SUBCOMMANDS,
        |name| {
            Ok(Some(
                if name == "APP_COUNT" { "3" } else { "ignored" }.into(),
            ))
        },
    ) else {
        panic!("expected a registered command")
    };
    assert_eq!(args[1], ["3"]);
    assert_eq!(args[3], ["a", "b"]);
    let config = config::parse("[say]\ncount=4\ntag=first\ntag=second", SUBCOMMANDS, 0).unwrap();
    assert_eq!(config[1], ["4"]);
    assert_eq!(config[3], ["first", "second"]);
    assert!(config::parse("[bad]\ncount=4", SUBCOMMANDS, 0).is_err());
}
