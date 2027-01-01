# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.11.5](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-writer-v0.11.4...rusty_xml-writer-v0.11.5) - 2027-01-01

### Other

- joined text, polls inside one token; docs say what is polled

## [0.11.4](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-writer-v0.11.3...rusty_xml-writer-v0.11.4) - 2026-12-30

### Other

- Released with the workspace; no changes of its own.

## [0.11.3](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-writer-v0.11.2...rusty_xml-writer-v0.11.3) - 2026-12-09

### Other

- No changes; released with the workspace version.

## [0.11.2](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-writer-v0.11.1...rusty_xml-writer-v0.11.2) - 2026-12-09

### Other

- The crate packages the workspace README (`readme.workspace = true`) instead of a copy, and its tests stay out of the package [#100](https://github.com/Remade-With-Rust/rusty_xml/issues/100), [#102](https://github.com/Remade-With-Rust/rusty_xml/issues/102), [#103](https://github.com/Remade-With-Rust/rusty_xml/pull/103), [#104](https://github.com/Remade-With-Rust/rusty_xml/pull/104).
- The workspace is formatted with its `rustfmt.toml` and Clippy-clean under `-D warnings`, and CI enforces both [#99](https://github.com/Remade-With-Rust/rusty_xml/issues/99), [#103](https://github.com/Remade-With-Rust/rusty_xml/pull/103).
- Its own `tests/` now covers its public API [#101](https://github.com/Remade-With-Rust/rusty_xml/issues/101), [#104](https://github.com/Remade-With-Rust/rusty_xml/pull/104).

## [0.11.0](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-writer-v0.10.6...rusty_xml-writer-v0.11.0) - 2026-11-28

### Breaking changes

- `xml_save_doc_with(doc, options, &ParseSettings)` replaces `xml_save_doc_interruptible`, with the same bytes and `Interrupted` error ([#92](https://github.com/Remade-With-Rust/rusty_xml/issues/92), [#93](https://github.com/Remade-With-Rust/rusty_xml/pull/93)).

## [0.10.5](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-writer-v0.10.4...rusty_xml-writer-v0.10.5) - 2026-11-20

### Fixed

- ship LICENSE-MIT, LICENSE-APACHE and NOTICE.md in every published crate

## [0.10.2](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-writer-v0.10.1...rusty_xml-writer-v0.10.2) - 2026-11-18

### Other

- push-parse length hint ([#75](https://github.com/Remade-With-Rust/rusty_xml/pull/75)); one tree walk, made cheaper ([#76](https://github.com/Remade-With-Rust/rusty_xml/pull/76))

## [0.9.1](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-writer-v0.9.0...rusty_xml-writer-v0.9.1) - 2026-11-14

### Added

- *(writer)* add xml_save_doc_interruptible ([#39](https://github.com/Remade-With-Rust/rusty_xml/pull/39))

### Other

- *(writer)* poll through an Option so the save loop is compiled once

## [0.9.0](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-writer-v0.8.5...rusty_xml-writer-v0.9.0) - 2026-11-13

### Fixed

- *(html)* write CR, TAB and LF raw in HTML output, as libxml2 does

## [0.8.5](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-writer-v0.8.4...rusty_xml-writer-v0.8.5) - 2026-11-13

### Fixed

- *(html)* doctype, unterminated comment and root rows from #16

## [0.8.4](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-writer-v0.8.3...rusty_xml-writer-v0.8.4) - 2026-11-12

### Fixed

- *(html)* build libxml2 2.15's trees (HTMLparser.c port)
