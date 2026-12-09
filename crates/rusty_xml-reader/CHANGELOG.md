# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.11.2](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-reader-v0.11.1...rusty_xml-reader-v0.11.2) - 2026-12-09

### Fixed

- *(reader)* on an attribute, the accessors describe the attribute ([#101](https://github.com/Remade-With-Rust/rusty_xml/pull/101))

### Other

- every published crate tests its own API (#101, #102)
- formatting, Clippy and minimum-Rust-version checks ([#99](https://github.com/Remade-With-Rust/rusty_xml/pull/99))
- one README, packaged by every published crate ([#100](https://github.com/Remade-With-Rust/rusty_xml/pull/100))

## [0.11.0](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-reader-v0.10.6...rusty_xml-reader-v0.11.0) - 2026-11-28

### Changed

- `xml_reader_for_memory_with` passes its `ParseSettings` to the parser unchanged now that both take the same type ([#92](https://github.com/Remade-With-Rust/rusty_xml/issues/92), [#93](https://github.com/Remade-With-Rust/rusty_xml/pull/93)).

## [0.10.5](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-reader-v0.10.4...rusty_xml-reader-v0.10.5) - 2026-11-20

### Fixed

- ship LICENSE-MIT, LICENSE-APACHE and NOTICE.md in every published crate

## [0.10.1](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-reader-v0.10.0...rusty_xml-reader-v0.10.1) - 2026-11-16

### Added

- one settings type, interruptible and encoding-aware DTD/XInclude/reader entries (#70, #71)
