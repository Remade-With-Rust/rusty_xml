# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.11.2](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-sax-v0.11.1...rusty_xml-sax-v0.11.2) - 2026-12-09

### Other

- every published crate tests its own API (#101, #102)
- formatting, Clippy and minimum-Rust-version checks ([#99](https://github.com/Remade-With-Rust/rusty_xml/pull/99))
- cargo fmt --all ([#99](https://github.com/Remade-With-Rust/rusty_xml/pull/99))
- one README, packaged by every published crate ([#100](https://github.com/Remade-With-Rust/rusty_xml/pull/100))

## [0.10.5](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-sax-v0.10.4...rusty_xml-sax-v0.10.5) - 2026-11-20

### Fixed

- ship LICENSE-MIT, LICENSE-APACHE and NOTICE.md in every published crate

## [0.9.1](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-sax-v0.9.0...rusty_xml-sax-v0.9.1) - 2026-11-14

### Fixed

- *(parser)* bound entity amplification as libxml2 does, keep push errors, add stop and cancel controls (#32, #35, #39, #40)
