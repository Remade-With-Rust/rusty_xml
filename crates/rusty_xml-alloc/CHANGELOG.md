# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.11.5](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-alloc-v0.11.4...rusty_xml-alloc-v0.11.5) - 2027-01-01

### Other

- joined text, polls inside one token; docs say what is polled

## [0.11.4](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-alloc-v0.11.3...rusty_xml-alloc-v0.11.4) - 2026-12-30

### Other

- Released with the workspace; no changes of its own.

## [0.11.3](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-alloc-v0.11.2...rusty_xml-alloc-v0.11.3) - 2026-12-09

### Other

- No changes; released with the workspace version.

## [0.11.2](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-alloc-v0.11.1...rusty_xml-alloc-v0.11.2) - 2026-12-09

### Changed

- Needs Rust 1.88, which `rusty_alloc` 2.x requires; the library crates keep 1.85, and CI checks both [#99](https://github.com/Remade-With-Rust/rusty_xml/issues/99), [#103](https://github.com/Remade-With-Rust/rusty_xml/pull/103).

### Other

- The crate packages the workspace README (`readme.workspace = true`) instead of a copy, and its tests stay out of the package [#100](https://github.com/Remade-With-Rust/rusty_xml/issues/100), [#102](https://github.com/Remade-With-Rust/rusty_xml/issues/102), [#103](https://github.com/Remade-With-Rust/rusty_xml/pull/103), [#104](https://github.com/Remade-With-Rust/rusty_xml/pull/104).
- The workspace is formatted with its `rustfmt.toml` and Clippy-clean under `-D warnings`, and CI enforces both [#99](https://github.com/Remade-With-Rust/rusty_xml/issues/99), [#103](https://github.com/Remade-With-Rust/rusty_xml/pull/103).
- Its own `tests/` now covers its public API [#101](https://github.com/Remade-With-Rust/rusty_xml/issues/101), [#104](https://github.com/Remade-With-Rust/rusty_xml/pull/104).

## [0.10.6](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-alloc-v0.10.5...rusty_xml-alloc-v0.10.6) - 2026-11-23

### Other

- bump rusty_alloc-api to 2.6.0 ([#90](https://github.com/Remade-With-Rust/rusty_xml/pull/90))

## [0.10.5](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-alloc-v0.10.4...rusty_xml-alloc-v0.10.5) - 2026-11-20

### Fixed

- ship LICENSE-MIT, LICENSE-APACHE and NOTICE.md in every published crate

## [0.8.5](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-alloc-v0.8.4...rusty_xml-alloc-v0.8.5) - 2026-11-13

### Other

- *(deps)* bump rusty_alloc-api to =2.5.0

## [0.8.4](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-alloc-v0.8.3...rusty_xml-alloc-v0.8.4) - 2026-11-12

### Other

- *(deps)* bump rusty_alloc-api to =2.4.0

## [0.8.3](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-alloc-v0.8.2...rusty_xml-alloc-v0.8.3) - 2026-10-17

### Other

- bump rusty_alloc-api to =2.2.6 ([#10](https://github.com/Remade-With-Rust/rusty_xml/pull/10))

## [0.8.2](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-alloc-v0.8.1...rusty_xml-alloc-v0.8.2) - 2026-10-08

### Other

- bump rusty_alloc-api to =2.2.5 ([#9](https://github.com/Remade-With-Rust/rusty_xml/pull/9))

## [0.8.1](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-alloc-v0.8.0...rusty_xml-alloc-v0.8.1) - 2026-08-29

### Other

- bump rusty_alloc-api to =1.1.6 ([#3](https://github.com/Remade-With-Rust/rusty_xml/pull/3))
