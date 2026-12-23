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
    fn test_heredoc_delimiter_boundaries() {
        let cases = [
            ("<<<END\n$name END\nEND", true),
            ("<<<END\n$name END\nstill body\nEND", true),
            ("<<<END\n{$name} END\nEND", true),
            ("<<<END\n$name->class END\nEND", true),
            ("<<<END\n$name[while] END\nEND", true),
            ("<<<END\n  $name END\n  END", true),
            ("<<<END\nENDmore\nEND0\nENDé\nEND", true),
            ("<<<END\nEND", true),
            ("<<<END\n\n\nEND", true),
            ("<<<END\n\n$name\n\nEND", true),
            ("<<<\"END\"\ntext\nEND", true),
            ("<<<'END'\n$name END\nEND", true),
            ("<<<'END'\nEND", true),
            ("<<<'END'\n\n\nEND", true),
            ("<<<'END'\n  text\n  END", true),
            ("<<<  END\ntext\nEND", true),
            ("<<< \"END\"\ntext\nEND", true),
            ("<<< 'END'\ntext\nEND", true),
            ("<<<ID123\ntext\nID123", true),
            ("<<<\"ID123\"\ntext\nID123", true),
            ("<<<'ID123'\ntext\nID123", true),
            ("<<<é𐀀\ntext\né𐀀", true),
            ("<<<\u{a0}END\ntext\n\u{a0}END", true),
            ("<<<\"\u{a0}END\"\ntext\n\u{a0}END", true),
            ("<<<OUTER\n{$fn(<<<INNER\ntext\nINNER)}\nOUTER", true),
            ("<<<END\r$name END\rEND", true),
            ("<<<END\r\n$name END\r\nEND", true),
            ("<<<'END'\rtext END\rEND", true),
            ("<<<'END'\r\ntext END\r\nEND", true),
            ("<<<E E", false),
            ("<<<\"ABC\ntext\nABC", false),
            ("<<<ID\"\na\nID", false),
            ("<<<123\nok\n123", false),
            ("<<<\"123\"\ntext\n123", false),
            ("<<<'123'\ntext\n123", false),
            ("<<<\"END'\ntext\nEND", false),
            ("<<<'END\"\ntext\nEND", false),
            ("<<<\" END\"\ntext\nEND", false),
            ("<<<' END'\ntext\nEND", false),
            ("<<<END \ntext\nEND", false),
            ("<<<\"END\" \ntext\nEND", false),
            ("<<<'END' \ntext\nEND", false),
            ("<<<END // comment\ntext\nEND", false),
            ("<<<\nEND\ntext\nEND", false),
            ("<<<END\ntext\n\u{b}END", false),
            ("<<<END\ntext\n\u{c}END", false),
            ("<<<END\ntext\n\u{a0}END", false),
            ("<<<END\ntext\n\u{2003}END", false),
        ];
        for (language, prefix) in [
            (super::LANGUAGE_PHP, "<?php\n"),
            (super::LANGUAGE_PHP_ONLY, ""),
        ] {
            let mut parser = tree_sitter::Parser::new();
            parser.set_language(&language.into()).unwrap();
            for (expression, valid) in cases {
                let source = format!("{prefix}$value = {expression};");
                let tree = parser.parse(&source, None).unwrap();
                assert_eq!(!tree.root_node().has_error(), valid, "{source:?}");
                if valid {
                    let expression = tree
                        .root_node()
                        .named_child(if prefix.is_empty() { 0 } else { 1 })
                        .unwrap()
                        .named_child(0)
                        .unwrap()
                        .child_by_field_name("right")
                        .unwrap();
                    let end = expression.child_by_field_name("end_tag").unwrap();
                    let label = source
                        .rsplit(['\n', '\r'])
                        .next()
                        .unwrap()
                        .trim_start_matches([' ', '\t'])
                        .strip_suffix(';')
                        .unwrap();
                    assert_eq!(
                        end.utf8_text(source.as_bytes()).unwrap(),
                        label,
                        "{source:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn test_incremental_heredoc_delimiters() {
        for (language, prefix) in [
            (super::LANGUAGE_PHP, "<?php\n"),
            (super::LANGUAGE_PHP_ONLY, ""),
        ] {
            let mut parser = tree_sitter::Parser::new();
            parser.set_language(&language.into()).unwrap();
            for newline in ["\n", "\r\n", "\r"] {
                let mut source =
                    format!("{prefix}$a = <<<END\n$x END\nEND;\n$b = <<<'SECOND'\ntext\nSECOND;\n")
                        .replace('\n', newline);
                let mut tree = parser.parse(&source, None).unwrap();
                assert!(!tree.root_node().has_error());
                for (needle, insertion) in [
                    ("$x END", "0"),
                    ("\nEND", "0\nEND"),
                    ("\nSECOND", "0\nSECOND"),
                ] {
                    let needle = needle.replace('\n', newline);
                    let insertion = insertion.replace('\n', newline);
                    let start = source.find(&needle).unwrap() + needle.len();
                    let point = tree_sitter::Point {
                        row: source[..start]
                            .bytes()
                            .filter(|byte| *byte == b'\n')
                            .count(),
                        column: start - source[..start].rfind('\n').map_or(0, |index| index + 1),
                    };
                    let mut end_point = point;
                    for byte in insertion.bytes() {
                        if byte == b'\n' {
                            end_point.row += 1;
                            end_point.column = 0;
                        } else {
                            end_point.column += 1;
                        }
                    }
                    tree.edit(&tree_sitter::InputEdit {
                        start_byte: start,
                        old_end_byte: start,
                        new_end_byte: start + insertion.len(),
                        start_position: point,
                        old_end_position: point,
                        new_end_position: end_point,
                    });
                    source.insert_str(start, &insertion);
                    let incremental = parser.parse(&source, Some(&tree)).unwrap();
                    let fresh = parser.parse(&source, None).unwrap();
                    assert!(!incremental.root_node().has_error(), "{source:?}");
                    assert_eq!(
                        incremental.root_node().to_sexp(),
                        fresh.root_node().to_sexp(),
                        "{source:?}"
                    );
                    let mut nodes = vec![(incremental.root_node(), fresh.root_node())];
                    while let Some((actual, expected)) = nodes.pop() {
                        assert_eq!(actual.byte_range(), expected.byte_range(), "{source:?}");
                        for index in 0..actual.child_count() {
                            nodes.push((
                                actual.child(index).unwrap(),
                                expected.child(index).unwrap(),
                            ));
                        }
                    }
                    tree = incremental;
                }
            }
        }
    }

    #[test]
    fn test_reserved_dynamic_variable_contexts() {
        let cases = [
            ("echo ${while};", false),
            ("echo ${class};", false),
            ("echo ${function};", false),
            ("echo ${match};", false),
            ("echo ${namespace};", false),
            ("echo ${while + 1};", false),
            ("echo while;", false),
            ("echo class;", false),
            ("echo (while);", false),
            ("echo ${foo};", true),
            ("echo ${int};", true),
            ("echo ${true};", true),
            ("echo ${null};", true),
            ("echo ${foo + 1};", true),
            ("echo ${$while};", true),
            ("echo $while;", true),
            ("echo \"${while}\";", true),
            ("echo \"${class}\";", true),
            ("echo \"${function}\";", true),
            ("echo \"${namespace}\";", true),
            ("echo \"${while[0]}\";", true),
            ("echo \"${function[0]}\";", true),
            ("echo \"${foo + 1}\";", true),
            ("echo \"${ foo}\";", true),
            ("echo \"${$while}\";", true),
            ("echo \"${while + 1}\";", false),
            ("echo \"${ while}\";", false),
            ("echo \"${function }\";", false),
            ("echo \"${while [0]}\";", false),
            ("echo while\\foo;", true),
            ("echo true\\foo;", true),
            ("echo Foo\\while;", true),
            ("echo \\while;", true),
            ("echo namespace\\while;", true),
            ("echo NAMESPACE\\Foo;", true),
            ("echo \\namespace\\while;", true),
            ("echo ${while\\foo};", true),
            ("echo ${\\while};", true),
            ("namespace while;", true),
            ("namespace Foo\\while;", true),
            ("use while\\Foo;", true),
            ("use Foo\\while\\{Bar, Baz};", true),
            ("new while\\class();", true),
            ("foo(while: 1);", true),
            ("class A { function f(STRING $v): static {} }", true),
            ("class A { function f(): static|false {} }", true),
            ("class A { function f(): ?static {} }", true),
        ];
        for (language, prefix) in [
            (super::LANGUAGE_PHP, "<?php\n"),
            (super::LANGUAGE_PHP_ONLY, ""),
        ] {
            let mut parser = tree_sitter::Parser::new();
            parser.set_language(&language.into()).unwrap();
            for (code, valid) in cases {
                let mut sources = vec![format!("{prefix}{code}")];
                if let Some(body) = code
                    .strip_prefix("echo \"")
                    .and_then(|body| body.strip_suffix("\";"))
                {
                    sources.push(format!("{prefix}echo `{body}`;"));
                    sources.push(format!("{prefix}echo <<<END\n{body}\nEND;"));
                }
                for source in sources {
                    let tree = parser.parse(&source, None).unwrap();
                    assert_eq!(!tree.root_node().has_error(), valid, "{source:?}");
                }
            }
        }
    }

    #[test]
    fn test_qualified_identifier_ranges() {
        for (language, tag) in [
            (super::LANGUAGE_PHP, "<?php\n"),
            (super::LANGUAGE_PHP_ONLY, ""),
        ] {
            let mut parser = tree_sitter::Parser::new();
            parser.set_language(&language.into()).unwrap();
            for (prefix, label) in [
                ("while", "foo"),
                ("true", "foo"),
                ("namespace", "while"),
                ("Foo", "class"),
                ("é𐀀", "function"),
            ] {
                for leading_slash in ["", "\\"] {
                    let qualified = format!("{leading_slash}{prefix}\\{label}");
                    for source in [
                        format!("{tag}echo \t{qualified};"),
                        format!("{tag}echo ${{{qualified}}};"),
                    ] {
                        let tree = parser.parse(&source, None).unwrap();
                        assert!(!tree.root_node().has_error(), "{source:?}");
                        let mut expected = Vec::new();
                        if prefix != "namespace" || !leading_slash.is_empty() {
                            let start = source.find(prefix).unwrap();
                            expected.push((prefix.to_string(), start..start + prefix.len()));
                        }
                        let start = source.rfind(label).unwrap();
                        expected.push((label.to_string(), start..start + label.len()));
                        let mut actual = Vec::new();
                        let mut nodes = vec![tree.root_node()];
                        while let Some(node) = nodes.pop() {
                            if node.kind() == "name" {
                                actual.push((
                                    node.utf8_text(source.as_bytes()).unwrap().to_string(),
                                    node.byte_range(),
                                ));
                            }
                            for index in (0..node.child_count()).rev() {
                                nodes.push(node.child(index).unwrap());
                            }
                        }
                        assert_eq!(actual, expected, "{source:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn test_keyword_named_argument_labels() {
        let labels = [
            "array",
            "static",
            "self",
            "parent",
            "namespace",
            "function",
            "fn",
            "match",
            "true",
            "false",
            "null",
            "while",
            "class",
            "return",
            "yield",
            "unset",
            "int",
            "callable",
            "string",
            "readonly",
            "include",
            "throw",
            "argument",
            "ARRAY",
            "FUNCTION",
            "é𐀀",
        ];
        for (language, prefix) in [
            (super::LANGUAGE_PHP, "<?php\n"),
            (super::LANGUAGE_PHP_ONLY, ""),
        ] {
            let mut parser = tree_sitter::Parser::new();
            parser.set_language(&language.into()).unwrap();
            for label in labels {
                for code in [
                    format!("foo({label}: 1);"),
                    format!("$o->foo({label}: 1);"),
                    format!("C::foo({label}: 1);"),
                    format!("new C({label}: 1);"),
                    format!("#[A({label}: 1)] class C {{}}"),
                    format!("foo({label} /* comment */ : 1);"),
                    format!("foo({label} // comment\n: 1);"),
                    format!("foo({label} # comment\n: 1);"),
                ] {
                    let source = format!("{prefix}{code}");
                    let tree = parser.parse(&source, None).unwrap();
                    assert!(!tree.root_node().has_error(), "{source:?}");
                    let mut nodes = vec![tree.root_node()];
                    let mut labels_found = 0;
                    while let Some(node) = nodes.pop() {
                        if node.kind() == "argument" {
                            let name = node.child_by_field_name("name").unwrap();
                            assert_eq!(name.kind(), "name", "{source:?}");
                            assert_eq!(name.child_count(), 0, "{source:?}");
                            assert_eq!(
                                name.utf8_text(source.as_bytes()).unwrap(),
                                label,
                                "{source:?}"
                            );
                            let start = source.find(label).unwrap();
                            assert_eq!(name.byte_range(), start..start + label.len(), "{source:?}");
                            labels_found += 1;
                        }
                        for index in 0..node.named_child_count() {
                            nodes.push(node.named_child(index.try_into().unwrap()).unwrap());
                        }
                    }
                    assert_eq!(labels_found, 1, "{source:?}");
                }
            }
            for (code, valid) in [
                ("foo(while);", false),
                ("foo(array);", false),
                ("foo(static);", false),
                ("foo(namespace);", false),
                ("foo(function);", false),
                ("foo(fn);", false),
                ("foo(match);", false),
                ("foo(class);", false),
                ("foo(while ? 1 : 2);", false),
                ("foo(while: ${while});", false),
                ("foo(self);", true),
                ("foo(parent);", true),
                ("foo(true);", true),
                ("foo($while);", true),
                ("foo(array: array(1));", true),
                ("foo(function: function() {});", true),
                ("foo(fn: fn() => 1);", true),
                ("foo(match: match($x) { default => 1 });", true),
                ("foo(static: static fn() => 1);", true),
                ("foo(namespace: namespace\\X);", true),
                ("foo(while: \"$x[while]\");", true),
                ("foo(true: true, false: false, null: null);", true),
            ] {
                let source = format!("{prefix}{code}");
                let tree = parser.parse(&source, None).unwrap();
                assert_eq!(!tree.root_node().has_error(), valid, "{source:?}");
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
