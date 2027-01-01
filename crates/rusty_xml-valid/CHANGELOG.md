# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.11.5](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-valid-v0.11.4...rusty_xml-valid-v0.11.5) - 2027-01-01

### Other

- joined text, polls inside one token; docs say what is polled

## [0.11.4](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-valid-v0.11.3...rusty_xml-valid-v0.11.4) - 2026-12-30

### Fixed

- C14N time grew with the cube of the namespaces in scope. Ordinary files take 23% less time ([#112](https://github.com/Remade-With-Rust/rusty_xml/issues/112), [#114](https://github.com/Remade-With-Rust/rusty_xml/pull/114)).

## [0.11.3](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-valid-v0.11.2...rusty_xml-valid-v0.11.3) - 2026-12-09

### Other

- No changes; released with the workspace version.

## [0.11.2](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-valid-v0.11.1...rusty_xml-valid-v0.11.2) - 2026-12-09

### Fixed

- A Schematron rule context is a pattern that matches anywhere: `context="r"` now applies to every `r` element. Evaluated as a relative path, a bare-name context matched nothing, so its assertions never ran and every document passed [#101](https://github.com/Remade-With-Rust/rusty_xml/issues/101), [#104](https://github.com/Remade-With-Rust/rusty_xml/pull/104).

### Other

- The crate packages the workspace README (`readme.workspace = true`) instead of a copy, and its tests stay out of the package [#100](https://github.com/Remade-With-Rust/rusty_xml/issues/100), [#102](https://github.com/Remade-With-Rust/rusty_xml/issues/102), [#103](https://github.com/Remade-With-Rust/rusty_xml/pull/103), [#104](https://github.com/Remade-With-Rust/rusty_xml/pull/104).
- The workspace is formatted with its `rustfmt.toml` and Clippy-clean under `-D warnings`, and CI enforces both [#99](https://github.com/Remade-With-Rust/rusty_xml/issues/99), [#103](https://github.com/Remade-With-Rust/rusty_xml/pull/103).
- Its own `tests/` now covers its public API [#101](https://github.com/Remade-With-Rust/rusty_xml/issues/101), [#104](https://github.com/Remade-With-Rust/rusty_xml/pull/104).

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
