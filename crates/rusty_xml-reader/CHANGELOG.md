# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.11.5](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-reader-v0.11.4...rusty_xml-reader-v0.11.5) - 2027-01-01

### Other

- joined text, polls inside one token; docs say what is polled

## [0.11.4](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-reader-v0.11.3...rusty_xml-reader-v0.11.4) - 2026-12-30

### Other

- Released with the workspace; no changes of its own.

## [0.11.3](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-reader-v0.11.2...rusty_xml-reader-v0.11.3) - 2026-12-09

### Other

- No changes; released with the workspace version.

## [0.11.2](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-reader-v0.11.1...rusty_xml-reader-v0.11.2) - 2026-12-09

### Fixed

- After `move_to_first_attribute` or `move_to_next_attribute`, the accessors describe the attribute, as libxml2's do: `node_type()` is `Attribute`, `name()`, `local_name()`, `prefix()` and `namespace_uri()` are the attribute's, and `depth()` is one below the element. Only `value()` used to follow the attribute [#101](https://github.com/Remade-With-Rust/rusty_xml/issues/101), [#104](https://github.com/Remade-With-Rust/rusty_xml/pull/104).

### Other

- The crate packages the workspace README (`readme.workspace = true`) instead of a copy, and its tests stay out of the package [#100](https://github.com/Remade-With-Rust/rusty_xml/issues/100), [#102](https://github.com/Remade-With-Rust/rusty_xml/issues/102), [#103](https://github.com/Remade-With-Rust/rusty_xml/pull/103), [#104](https://github.com/Remade-With-Rust/rusty_xml/pull/104).
- The workspace is formatted with its `rustfmt.toml` and Clippy-clean under `-D warnings`, and CI enforces both [#99](https://github.com/Remade-With-Rust/rusty_xml/issues/99), [#103](https://github.com/Remade-With-Rust/rusty_xml/pull/103).
- Its own `tests/` now covers its public API [#101](https://github.com/Remade-With-Rust/rusty_xml/issues/101), [#104](https://github.com/Remade-With-Rust/rusty_xml/pull/104).

## [0.11.0](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-reader-v0.10.6...rusty_xml-reader-v0.11.0) - 2026-11-28

### Changed

- `xml_reader_for_memory_with` passes its `ParseSettings` to the parser unchanged now that both take the same type ([#92](https://github.com/Remade-With-Rust/rusty_xml/issues/92), [#93](https://github.com/Remade-With-Rust/rusty_xml/pull/93)).

## [0.10.5](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-reader-v0.10.4...rusty_xml-reader-v0.10.5) - 2026-11-20

### Fixed

- ship LICENSE-MIT, LICENSE-APACHE and NOTICE.md in every published crate

## [0.10.1](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-reader-v0.10.0...rusty_xml-reader-v0.10.1) - 2026-11-16

### Added

- one settings type, interruptible and encoding-aware DTD/XInclude/reader entries (#70, #71)
