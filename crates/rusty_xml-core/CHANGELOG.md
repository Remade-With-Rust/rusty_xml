# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.11.2](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-core-v0.11.1...rusty_xml-core-v0.11.2) - 2026-12-09

### Fixed

- the workspace's Clippy warnings ([#99](https://github.com/Remade-With-Rust/rusty_xml/pull/99))

### Other

- every published crate tests its own API (#101, #102)
- no test module in the middle of production code ([#102](https://github.com/Remade-With-Rust/rusty_xml/pull/102))
- formatting, Clippy and minimum-Rust-version checks ([#99](https://github.com/Remade-With-Rust/rusty_xml/pull/99))
- cargo fmt --all ([#99](https://github.com/Remade-With-Rust/rusty_xml/pull/99))
- one README, packaged by every published crate ([#100](https://github.com/Remade-With-Rust/rusty_xml/pull/100))

## [0.11.1](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-core-v0.11.0...rusty_xml-core-v0.11.1) - 2026-11-28

### Fixed

- `decode_input` no longer lets a document's declaration overrule the caller's encoding: a UTF-8 hint used to let a declared ISO-8859-1 re-decode text that was already UTF-8 ([#84](https://github.com/Remade-With-Rust/rusty_xml/issues/84), [#96](https://github.com/Remade-With-Rust/rusty_xml/pull/96)).

## 0.11.0 - 2026-11-28

### Added

- First release: the code the XML and HTML parsers share, split from `rusty_xml-parser`. It holds the error type, byte decoding and its tables, the node-arena rule, the attribute-duplicate set, numeric character references and the `XML_PARSE_*` option bits. The parsers' plumbing is public but hidden from the docs ([#92](https://github.com/Remade-With-Rust/rusty_xml/issues/92), [#93](https://github.com/Remade-With-Rust/rusty_xml/pull/93)).

