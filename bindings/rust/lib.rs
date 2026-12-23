//! This crate provides PHP language support for the [tree-sitter][] parsing library.
//!
//! Typically, you will use the [LANGUAGE_PHP][] constant to add this language to a
//! tree-sitter [Parser][], and then use the parser to parse some code:
//!
//! ```
//! use tree_sitter::Parser;
//!
//! let code = r#"
//! <?php
//!   echo "Hello, World!";
//! ?>
//! "#;
//! let mut parser = Parser::new();
//! let language = tree_sitter_php::LANGUAGE_PHP;
//! parser
//!     .set_language(&language.into())
//!     .expect("Error loading PHP parser");
//! let tree = parser.parse(code, None).unwrap();
//! assert!(!tree.root_node().has_error());
//! ```
//!
//! [Parser]: https://docs.rs/tree-sitter/*/tree_sitter/struct.Parser.html
//! [tree-sitter]: https://tree-sitter.github.io/

use tree_sitter_language::LanguageFn;

extern "C" {
    fn tree_sitter_php() -> *const ();
    fn tree_sitter_php_only() -> *const ();
}

/// The tree-sitter [`LanguageFn`] for PHP.
///
/// [LanguageFn]: https://docs.rs/tree-sitter-language/*/tree_sitter_language/struct.LanguageFn.html
pub const LANGUAGE_PHP: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_php) };

/// The tree-sitter [`LanguageFn`] for PHP-Only.
///
/// [LanguageFn]: https://docs.rs/tree-sitter-language/*/tree_sitter_language/struct.LanguageFn.html
pub const LANGUAGE_PHP_ONLY: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_php_only) };

/// The content of the [`node-types.json`][] file for this grammar.
///
/// [`node-types.json`]: https://tree-sitter.github.io/tree-sitter/using-parsers#static-node-types
pub const PHP_NODE_TYPES: &str = include_str!("../../php/src/node-types.json");
pub const PHP_ONLY_NODE_TYPES: &str = include_str!("../../php_only/src/node-types.json");

/// The syntax highlighting query for PHP.
pub const HIGHLIGHTS_QUERY: &str = include_str!("../../queries/highlights.scm");

/// The injection query for PHP.
pub const INJECTIONS_QUERY: &str = include_str!("../../queries/injections.scm");

/// The symbol tagging query for PHP.
pub const TAGS_QUERY: &str = include_str!("../../queries/tags.scm");

#[cfg(test)]
mod tests {
    #[test]
    fn test_php_grammar() {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&super::LANGUAGE_PHP.into())
            .expect("Error loading PHP parser");

        let code = r#"<?php echo "Hello, World!";"#;

        let tree = parser.parse(code, None).unwrap();
        let root = tree.root_node();
        assert!(!root.has_error());
    }

    #[test]
    fn test_php_only_grammar() {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&super::LANGUAGE_PHP_ONLY.into())
            .expect("Error loading PHP-Only parser");

        let code = r#"echo "Hello, World!";"#;

        let tree = parser.parse(code, None).unwrap();
        let root = tree.root_node();
        assert!(!root.has_error());
    }

    fn sequential_heredocs(prefix: &str, count: usize, tag: &str) -> String {
        let block = format!("$a = <<<{tag}\nx\n{tag};\n");
        let mut src = String::from(prefix);
        src.reserve(block.len() * count);
        for _ in 0..count {
            src.push_str(&block);
        }
        src
    }

    fn assert_no_error(language: tree_sitter_language::LanguageFn, code: &str) {
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&language.into())
            .expect("Error loading parser");
        let tree = parser.parse(code, None).unwrap();
        assert!(!tree.root_node().has_error());
    }

    fn interpolated_property_ranges(
        node: tree_sitter::Node<'_>,
        source: &[u8],
        ranges: &mut Vec<(usize, usize, String)>,
    ) {
        if node.kind() == "member_access_expression" {
            let name = node.child_by_field_name("name").unwrap();
            assert_eq!(name.kind(), "name");
            ranges.push((
                name.start_byte(),
                name.end_byte(),
                name.utf8_text(source).unwrap().to_owned(),
            ));
        }
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            interpolated_property_ranges(child, source, ranges);
        }
    }

    #[test]
    fn test_interpolated_property_boundaries() {
        let cases = [
            ("class", "class"),
            ("function", "function"),
            ("CLASS", "CLASS"),
            ("match", "match"),
            ("static", "static"),
            ("false", "false"),
            ("int", "int"),
            ("class𐐀", "class𐐀"),
            ("thing𐐀", "thing𐐀"),
            ("function\u{a0}more", "function\u{a0}more"),
            ("thing\u{a0}more", "thing\u{a0}more"),
            ("\u{a0}class", "\u{a0}class"),
            ("class\u{200b}more", "class\u{200b}more"),
            ("thing\u{2060}more", "thing\u{2060}more"),
            ("function\u{feff}more", "function\u{feff}more"),
            ("𐀀", "𐀀"),
            ("😀9", "😀9"),
            ("yield from", "yield"),
            ("yield\tfrom", "yield"),
            ("class.more", "class"),
            ("class->function", "class"),
            ("function!", "function"),
        ];
        for (language, prefix) in [
            (super::LANGUAGE_PHP, "<?php\n"),
            (super::LANGUAGE_PHP_ONLY, ""),
        ] {
            let mut parser = tree_sitter::Parser::new();
            parser.set_language(&language.into()).unwrap();
            for (label, expected) in cases {
                for source in [
                    format!("{prefix}echo \"$o->{label}\";"),
                    format!("{prefix}echo <<<END\n$o->{label}\nEND;"),
                    format!("{prefix}echo `$o->{label}`;"),
                ] {
                    let tree = parser.parse(&source, None).unwrap();
                    assert!(!tree.root_node().has_error(), "{source:?}");
                    let start = source.find("->").unwrap() + 2;
                    let mut ranges = Vec::new();
                    interpolated_property_ranges(tree.root_node(), source.as_bytes(), &mut ranges);
                    assert_eq!(
                        ranges,
                        vec![(start, start + expected.len(), expected.to_string())],
                        "{source:?}",
                    );
                }
            }
        }
    }

    #[test]
    fn test_identifier_whitespace_boundaries() {
        for language in [super::LANGUAGE_PHP, super::LANGUAGE_PHP_ONLY] {
            let mut parser = tree_sitter::Parser::new();
            parser.set_language(&language.into()).unwrap();
            for character in [
                '\u{80}', '\u{85}', '\u{a0}', '\u{1680}', '\u{2000}', '\u{200b}', '\u{2028}',
                '\u{2029}', '\u{202f}', '\u{205f}', '\u{2060}', '\u{3000}', '\u{feff}', '\u{ff00}',
                '𐀀', '😀',
            ] {
                for label in [format!("class{character}more"), format!("{character}name")] {
                    for code in [
                        format!("${label} = 1;"),
                        format!("function {label}() {{}}"),
                        format!("class {label} {{}}"),
                        format!("const {label} = 1;"),
                        format!("namespace {label};"),
                        format!("use {label}\\Thing;"),
                        format!("$o->{label};"),
                    ] {
                        let source = format!("<?php\n{code}");
                        let tree = parser.parse(&source, None).unwrap();
                        assert!(!tree.root_node().has_error(), "{source:?}");
                        let start = source.find(&label).unwrap();
                        let end = start + label.len();
                        let name = tree
                            .root_node()
                            .named_descendant_for_byte_range(start, end)
                            .unwrap();
                        assert_eq!(name.kind(), "name", "{source:?}");
                        assert_eq!(name.byte_range(), start..end, "{source:?}");
                    }
                }
            }
            for whitespace in [" ", "\t", "\r", "\n", "\r\n"] {
                let source = format!("<?php\n$a = 1;{whitespace}$b = 2;");
                let tree = parser.parse(&source, None).unwrap();
                assert!(!tree.root_node().has_error(), "{source:?}");
            }
            for whitespace in ["\u{b}", "\u{c}", "\u{a0}", "\u{200b}", "\u{feff}"] {
                let source = format!("<?php\n$a = 1;{whitespace}$b = 2;");
                let tree = parser.parse(&source, None).unwrap();
                assert!(tree.root_node().has_error(), "{source:?}");
            }
        }
    }

    #[test]
    fn test_text_after_php_end_tag() {
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&super::LANGUAGE_PHP.into()).unwrap();
        for text in ["#", "# comment", "#[attribute]", "\u{a0}text"] {
            let source = format!("<?php echo 1;?>{text}<?php echo 2;");
            let tree = parser.parse(&source, None).unwrap();
            assert!(!tree.root_node().has_error(), "{source:?}");
            let start = source.find("?>").unwrap() + 2;
            let node = tree
                .root_node()
                .named_descendant_for_byte_range(start, start + text.len())
                .unwrap();
            assert_eq!(node.kind(), "text", "{source:?}");
            assert_eq!(
                node.utf8_text(source.as_bytes()).unwrap(),
                text,
                "{source:?}"
            );
        }
    }

    #[test]
    fn test_literal_minus_in_interpolated_strings() {
        let cases = [
            "~",
            "a~b",
            "~~~[text]",
            "~$x",
            "$x~",
            "$x~~",
            "$x~[0]",
            "$x~>",
            "$x->class~",
            "$x[0]~",
            "~{$x}~",
            "~$x->class~~$x[0]~",
            "~\\n~$x~",
        ];
        for (language, prefix) in [
            (super::LANGUAGE_PHP, "<?php\n"),
            (super::LANGUAGE_PHP_ONLY, ""),
        ] {
            let mut parser = tree_sitter::Parser::new();
            parser.set_language(&language.into()).unwrap();
            for template in cases {
                for body in [
                    format!("echo \"{template}\";"),
                    format!("echo `{template}`;"),
                    format!("echo <<<END\n{template}\nEND;"),
                ] {
                    let source = format!("{prefix}{}", body.replace('~', "-"));
                    let reference_source = format!("{prefix}{}", body.replace('~', "+"));
                    let tree = parser.parse(&source, None).unwrap();
                    let reference = parser.parse(&reference_source, None).unwrap();
                    assert!(!tree.root_node().has_error(), "{source:?}");
                    assert!(!reference.root_node().has_error(), "{reference_source:?}");
                    let mut nodes = vec![(tree.root_node(), reference.root_node())];
                    while let Some((actual, expected)) = nodes.pop() {
                        assert_eq!(actual.kind(), expected.kind(), "{source:?}");
                        assert_eq!(actual.byte_range(), expected.byte_range(), "{source:?}");
                        assert_eq!(actual.child_count(), expected.child_count(), "{source:?}");
                        for index in 0..actual.child_count() {
                            nodes.push((
                                actual.child(index).unwrap(),
                                expected.child(index).unwrap(),
                            ));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn test_interpolated_keyword_array_keys() {
        let cases = [
            ("while", true),
            ("class", true),
            ("function", true),
            ("match", true),
            ("namespace", true),
            ("int", true),
            ("true", true),
            ("null", true),
            ("1", true),
            ("$while", true),
            ("while + 1", false),
        ];
        for (language, prefix) in [
            (super::LANGUAGE_PHP, "<?php\n"),
            (super::LANGUAGE_PHP_ONLY, ""),
        ] {
            let mut parser = tree_sitter::Parser::new();
            parser.set_language(&language.into()).unwrap();
            for (key, valid) in cases {
                for source in [
                    format!("{prefix}echo \"$x[{key}]\";"),
                    format!("{prefix}echo `$x[{key}]`;"),
                    format!("{prefix}echo <<<END\n$x[{key}]\nEND;"),
                ] {
                    let tree = parser.parse(&source, None).unwrap();
                    assert_eq!(!tree.root_node().has_error(), valid, "{source:?}");
                    if valid && key.as_bytes()[0].is_ascii_alphabetic() {
                        let start = source.find('[').unwrap() + 1;
                        let end = start + key.len();
                        let name = tree
                            .root_node()
                            .named_descendant_for_byte_range(start, end)
                            .unwrap();
                        assert_eq!(name.kind(), "name", "{source:?}");
                        assert_eq!(name.byte_range(), start..end, "{source:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn test_many_sequential_heredocs() {
        let long_tag = "HEREDOC_".repeat(30);
        assert_no_error(
            super::LANGUAGE_PHP,
            &sequential_heredocs("<?php\n", 20, &long_tag),
        );
        assert_no_error(
            super::LANGUAGE_PHP,
            &sequential_heredocs("<?php\n", 250, "EOD"),
        );
        assert_no_error(
            super::LANGUAGE_PHP_ONLY,
            &sequential_heredocs("", 20, &long_tag),
        );
        assert_no_error(
            super::LANGUAGE_PHP_ONLY,
            &sequential_heredocs("", 250, "EOD"),
        );
    }
}
