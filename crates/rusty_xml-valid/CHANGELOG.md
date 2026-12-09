# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.11.2](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-valid-v0.11.1...rusty_xml-valid-v0.11.2) - 2026-12-09

### Fixed

- *(valid)* a Schematron rule context matches anywhere ([#101](https://github.com/Remade-With-Rust/rusty_xml/pull/101))
- the workspace's Clippy warnings ([#99](https://github.com/Remade-With-Rust/rusty_xml/pull/99))

### Other

- every published crate tests its own API (#101, #102)
- formatting, Clippy and minimum-Rust-version checks ([#99](https://github.com/Remade-With-Rust/rusty_xml/pull/99))
- cargo fmt --all ([#99](https://github.com/Remade-With-Rust/rusty_xml/pull/99))
- one README, packaged by every published crate ([#100](https://github.com/Remade-With-Rust/rusty_xml/pull/100))

## [0.11.0](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-valid-v0.10.6...rusty_xml-valid-v0.11.0) - 2026-11-28

### Breaking changes

- `xml_validate_document_with`, `xml_validate_dtd_with`, `xml_relaxng_validate_doc_with`, `xml_schematron_validate_doc_with`, `xml_schema_validate_doc_with` and `xml_c14n_doc_dump_memory_with` take `&ParseSettings`. They replace the `*_interruptible` forms, with the same results and `ValidError`. Pass `&ParseSettings::new().with_interrupt(i)` ([#92](https://github.com/Remade-With-Rust/rusty_xml/issues/92), [#93](https://github.com/Remade-With-Rust/rusty_xml/pull/93)).

## [0.10.5](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-valid-v0.10.4...rusty_xml-valid-v0.10.5) - 2026-11-20

### Fixed

- ship LICENSE-MIT, LICENSE-APACHE and NOTICE.md in every published crate

## [0.10.2](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-valid-v0.10.1...rusty_xml-valid-v0.10.2) - 2026-11-18

### Other

- push-parse length hint ([#75](https://github.com/Remade-With-Rust/rusty_xml/pull/75)); one tree walk, made cheaper ([#76](https://github.com/Remade-With-Rust/rusty_xml/pull/76))

## [0.9.5](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-valid-v0.9.4...rusty_xml-valid-v0.9.5) - 2026-11-15

### Performance

- *(valid)* index attribute declarations per validation, share identical follow sets, and stop Schematron inside one evaluation when interrupted: 20,000 elements against 8,000 declared element types validate in 17.6 ms instead of 1,675 ms, and 64 large repeated content models use 20 MiB instead of 2 GiB ([#58](https://github.com/Remade-With-Rust/rusty_xml/issues/58))

### Fixed

- *(valid)* RelaxNG sequences keep order, choices reconsider, siblings linear (#57, #58)

### Other

- Merge branch 'batch/57-rng' into release/0.9.5

## [0.9.4](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-valid-v0.9.3...rusty_xml-valid-v0.9.4) - 2026-11-15

### Fixed

- *(valid)* memoise RelaxNG matching once it backtracks ([#56](https://github.com/Remade-With-Rust/rusty_xml/pull/56))

## [0.9.1](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-valid-v0.9.0...rusty_xml-valid-v0.9.1) - 2026-11-14

### Added

- *(valid)* interruptible RelaxNG, XSD, Schematron and C14N, with bounded stack and time (#39, #41)

### Fixed

- *(valid)* match DTD content models in linear time and report non-deterministic ones ([#36](https://github.com/Remade-With-Rust/rusty_xml/pull/36))
