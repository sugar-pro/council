//! T05 — ملف الإعداد. ملف محمي.
use council_app::*;
use council_llm::MicroUsd;

const EXAMPLE: &str = include_str!("../../../council.example.toml");

#[test]
fn money_is_parsed_exactly() {
    assert_eq!(parse_usd("2.00"), Ok(MicroUsd(2_000_000)));
    assert_eq!(parse_usd("0.000001"), Ok(MicroUsd(1)));
    assert_eq!(parse_usd("15"), Ok(MicroUsd(15_000_000)));
    for bad in [
        "",
        "-1",
        "+1",
        "1e3",
        "1.",
        ".5",
        "1.0000001",
        "abc",
        " 1",
        "99999999999999999999",
    ] {
        assert!(parse_usd(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn the_shipped_example_is_valid() {
    let c = parse_config(EXAMPLE).unwrap();
    assert_eq!(c.depth, Depth::Balanced);
    assert_eq!(c.max_cost, MicroUsd(2_000_000));
    let ids: Vec<_> = c.members.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["advisor", "critic", "ruler"]);
    assert_eq!(c.members[1].role, Role::Critic);
}

#[test]
fn mistakes_are_refused_not_ignored() {
    let cases = [
        EXAMPLE.replace("depth = \"balanced\"", "depth = \"deep\""),
        EXAMPLE.replace("max_cost_usd = \"2.00\"", "max_cost_usd = \"0\""),
        EXAMPLE.replace("max_cost_usd", "max_cost"),
        EXAMPLE.replace("role = \"critic\"", "role = \"advisor\""),
        EXAMPLE.replace("role = \"ruler\"", "role = \"critic\""),
        EXAMPLE.replace("max_output_tokens = 2000", "max_output_tokens = 0"),
        EXAMPLE.replace(
            "max_output_tokens = 2000",
            "max_output_tokens = 2000\ncolour = 1",
        ),
    ];
    for text in cases {
        assert!(parse_config(&text).is_err(), "accepted: {text}");
    }
    let quick = EXAMPLE
        .replace("depth = \"balanced\"", "depth = \"quick\"")
        .replace("role = \"ruler\"", "role = \"critic\"");
    assert!(parse_config(&quick).is_ok());
}

#[test]
fn a_key_pasted_into_the_file_is_refused_and_never_echoed() {
    let secret = "sk-SECRET-1234567890abcdef";
    let cases = [
        EXAMPLE.replacen(
            "api_key_env = \"COUNCIL_API_KEY\"",
            &format!("api_key_env = \"{secret}\""),
            1,
        ),
        EXAMPLE.replacen(
            "api_key_env = \"COUNCIL_API_KEY\"",
            &format!("api_key = \"{secret}\""),
            1,
        ),
        EXAMPLE.replacen(
            "api_key_env = \"COUNCIL_API_KEY\"",
            &format!("api_key_env = \"{secret}"),
            1,
        ),
    ];
    for text in cases {
        let e = parse_config(&text).unwrap_err();
        assert!(!e.to_string().contains("SECRET"), "{e}");
        assert!(!format!("{e:?}").contains("SECRET"));
    }
}
