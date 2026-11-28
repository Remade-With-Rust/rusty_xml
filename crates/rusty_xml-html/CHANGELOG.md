# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.11.1](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-html-v0.11.0...rusty_xml-html-v0.11.1) - 2026-11-28

### Fixed

- *(parser,html)* the encoding argument and XML_PARSE_IGNORE_ENC decide over the declaration ([#84](https://github.com/Remade-With-Rust/rusty_xml/pull/84))

## 0.11.0 - 2026-11-28

### Added

- First release: the HTML parser (libxml2 2.15 `HTMLparser.c` semantics), split from `rusty_xml-parser`. It depends on `rusty_xml-core` and `rusty_xml-tree`, not on the XML parser. `html_read_memory_with` takes `&ParseSettings`, which is re-exported here ([#92](https://github.com/Remade-With-Rust/rusty_xml/issues/92), [#93](https://github.com/Remade-With-Rust/rusty_xml/pull/93)).

