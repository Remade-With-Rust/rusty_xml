# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.11.4](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-html-v0.11.3...rusty_xml-html-v0.11.4) - 2026-12-30

### Added

- caps on nodes and attributes, and an event interface for HTML (#110, #111)

### Fixed

- IGNORE_ENC after a restarted scan, six superlinear inputs, late cancels (#113, #112, #109)

### Other

- faster HTML names, entities and 8-bit decoding; a smaller duplicate index
- 28,852 active installs
- 28,705 active installs

## [0.11.3](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-html-v0.11.2...rusty_xml-html-v0.11.3) - 2026-12-09

### Other

- No changes; released with the workspace version.

## [0.11.2](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-html-v0.11.1...rusty_xml-html-v0.11.2) - 2026-12-09

### Other

- The crate packages the workspace README (`readme.workspace = true`) instead of a copy, and its tests stay out of the package [#100](https://github.com/Remade-With-Rust/rusty_xml/issues/100), [#102](https://github.com/Remade-With-Rust/rusty_xml/issues/102), [#103](https://github.com/Remade-With-Rust/rusty_xml/pull/103), [#104](https://github.com/Remade-With-Rust/rusty_xml/pull/104).
- The workspace is formatted with its `rustfmt.toml` and Clippy-clean under `-D warnings`, and CI enforces both [#99](https://github.com/Remade-With-Rust/rusty_xml/issues/99), [#103](https://github.com/Remade-With-Rust/rusty_xml/pull/103).
- Its own `tests/` now covers its public API [#101](https://github.com/Remade-With-Rust/rusty_xml/issues/101), [#104](https://github.com/Remade-With-Rust/rusty_xml/pull/104).

## [0.11.1](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-html-v0.11.0...rusty_xml-html-v0.11.1) - 2026-11-28

### Fixed

- An XML declaration's `encoding` is no longer used to decode an HTML page; libxml2 reads a leading `<?xm` as UTF-8 ([#84](https://github.com/Remade-With-Rust/rusty_xml/issues/84), [#96](https://github.com/Remade-With-Rust/rusty_xml/pull/96)).

### Added

- `HTML_PARSE_IGNORE_ENC`: ignore a `<meta>` charset, as libxml2's flag (the same bit as `XML_PARSE_IGNORE_ENC`) does. The first non-ASCII byte still decides ([#84](https://github.com/Remade-With-Rust/rusty_xml/issues/84), [#96](https://github.com/Remade-With-Rust/rusty_xml/pull/96)).

## 0.11.0 - 2026-11-28

### Added

- First release: the HTML parser (libxml2 2.15 `HTMLparser.c` semantics), split from `rusty_xml-parser`. It depends on `rusty_xml-core` and `rusty_xml-tree`, not on the XML parser. `html_read_memory_with` takes `&ParseSettings`, which is re-exported here ([#92](https://github.com/Remade-With-Rust/rusty_xml/issues/92), [#93](https://github.com/Remade-With-Rust/rusty_xml/pull/93)).

