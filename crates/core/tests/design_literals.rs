//! Keeps hardcoded design values from growing (`docs/PROJECT_CANON.md`, rule 6).
//!
//! Every crate has a ceiling for each kind of literal in its `src/`. New code takes its values from
//! `theme`, `design`, `spring` and `motion`. When you replace literals with tokens, lower the
//! ceiling; never raise it to make a change pass.

mod support;

use support::{read, repo, rust_files, without_tests};

const KINDS: [&str; 5] = [
    "colours",
    "springs",
    "radii",
    "font sizes",
    "double alpha (`color_with_alpha` already multiplies by the alpha of the colour)",
];

/// Ceilings in the order of `KINDS`. `core/src/spring.rs` and `gfx/src/theme.rs` are the sources of
/// the tokens and are not counted.
const CEILINGS: &[(&str, [usize; 5])] = &[
    ("app", [0, 0, 0, 0, 0]),
    ("core", [0, 0, 0, 0, 0]),
    ("dock", [7, 0, 8, 0, 0]),
    ("gfx", [132, 0, 42, 3, 2]),
    ("launchpad", [9, 0, 1, 0, 0]),
    ("powertools", [27, 0, 8, 0, 0]),
    ("settings_ui", [23, 0, 14, 0, 0]),
    ("spotlight", [3, 0, 0, 0, 0]),
    ("topbar", [184, 0, 98, 0, 11]),
    ("widgets", [93, 0, 20, 2, 1]),
    ("win_shell", [0, 0, 0, 0, 0]),
];

fn starts_with_digit(s: &str) -> bool {
    s.trim_start().starts_with(|c: char| c.is_ascii_digit())
}

/// Counts `<open> <first field>: <digit>`, e.g. `D2D1_COLOR_F { r: 0.2`, across line breaks.
fn count_literals(src: &str, open: &str, field: &str) -> usize {
    src.match_indices(open)
        .filter(|(at, _)| {
            src[at + open.len()..]
                .trim_start()
                .strip_prefix('{')
                .and_then(|rest| rest.trim_start().strip_prefix(field))
                .is_some_and(starts_with_digit)
        })
        .count()
}

/// Counts `<prefix>` followed by a number, e.g. `radiusX: 4.0`.
fn count_numbers(src: &str, prefix: &str) -> usize {
    src.match_indices(prefix)
        .filter(|(at, _)| starts_with_digit(&src[at + prefix.len()..]))
        .count()
}

/// Counts `color_with_alpha(c, c.a * ..)`: the alpha of `c` is applied twice.
fn count_double_alpha(src: &str) -> usize {
    const CALL: &str = "color_with_alpha(";
    src.match_indices(CALL)
        .filter(|(at, _)| {
            let args = &src[at + CALL.len()..];
            args.split_once(',').is_some_and(|(color, rest)| {
                let color = color.trim();
                !color.contains('(')
                    && rest
                        .trim_start()
                        .strip_prefix(color)
                        .and_then(|r| r.strip_prefix(".a"))
                        .is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric()))
            })
        })
        .count()
}

fn measure(name: &str) -> [usize; 5] {
    let mut found = [0; 5];
    for file in rust_files(&repo().join("crates").join(name).join("src")) {
        if file.ends_with("gfx/src/theme.rs") || file.ends_with("core/src/spring.rs") {
            continue;
        }
        let src = read(&file);
        let code = without_tests(&src);
        found[0] += count_literals(&src, "D2D1_COLOR_F", "r:");
        found[1] += count_literals(&src, "SpringConfig", "stiffness:");
        found[2] += count_numbers(code, "radiusX:");
        found[3] += count_numbers(code, "create_font(") + count_numbers(code, "create_font_ex(");
        found[4] += count_double_alpha(code);
    }
    found
}

#[test]
fn counts_only_numeric_literals() {
    let src = "D2D1_COLOR_F {\r\n r: 0.2, g } D2D1_COLOR_F { r: c.r } D2D1_COLOR_F{ r:1.0 } -> D2D1_COLOR_F {";
    assert_eq!(count_literals(src, "D2D1_COLOR_F", "r:"), 2);
    assert_eq!(count_numbers("radiusX: 4.0, radiusX: r", "radiusX:"), 1);
    let twice = "color_with_alpha(c, c.a * f); color_with_alpha(t.x,\n t.x.a)";
    assert_eq!(count_double_alpha(twice), 2);
    assert_eq!(
        count_double_alpha("color_with_alpha(c, f); color_with_alpha(c, c.accent)"),
        0
    );
}

#[test]
fn hardcoded_design_values_do_not_grow() {
    let mut over = Vec::new();
    for (name, ceilings) in CEILINGS {
        for (kind, (found, max)) in KINDS.iter().zip(measure(name).iter().zip(ceilings)) {
            if found > max {
                over.push(format!("{name}: {found} {kind}, the ceiling is {max}"));
            }
        }
    }
    assert!(
        over.is_empty(),
        "new hardcoded values, use the tokens of `theme`/`design`/`spring` instead:\n{}",
        over.join("\n")
    );
}

#[test]
fn every_crate_has_a_ceiling() {
    for entry in std::fs::read_dir(repo().join("crates")).unwrap().flatten() {
        let name = entry.file_name().into_string().unwrap();
        assert!(
            CEILINGS.iter().any(|(n, _)| *n == name),
            "add `{name}` to CEILINGS with zeros"
        );
    }
}
