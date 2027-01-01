# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.11.5](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-xpath-v0.11.4...rusty_xml-xpath-v0.11.5) - 2027-01-01

### Other

- joined text, polls inside one token; docs say what is polled

## [0.11.4](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-xpath-v0.11.3...rusty_xml-xpath-v0.11.4) - 2026-12-30

### Other

- Released with the workspace; no changes of its own.

## [0.11.3](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-xpath-v0.11.2...rusty_xml-xpath-v0.11.3) - 2026-12-09

### Added

- `XmlXPathContext::set_strict_prefixes`: fail a name test whose prefix was never registered, with libxml2's "Undefined namespace prefix: p", instead of matching the literal prefix in the document. Off by default; the default behaviour is unchanged ([#101](https://github.com/Remade-With-Rust/rusty_xml/issues/101), [#106](https://github.com/Remade-With-Rust/rusty_xml/pull/106)).

## [0.11.2](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-xpath-v0.11.1...rusty_xml-xpath-v0.11.2) - 2026-12-09

### Documented

- `register_ns`: a prefix that was never registered matches the literal prefix in the document, where libxml2 reports "Undefined namespace prefix". Behaviour is unchanged [#101](https://github.com/Remade-With-Rust/rusty_xml/issues/101), [#104](https://github.com/Remade-With-Rust/rusty_xml/pull/104).

### Other

- The crate packages the workspace README (`readme.workspace = true`) instead of a copy, and its tests stay out of the package [#100](https://github.com/Remade-With-Rust/rusty_xml/issues/100), [#102](https://github.com/Remade-With-Rust/rusty_xml/issues/102), [#103](https://github.com/Remade-With-Rust/rusty_xml/pull/103), [#104](https://github.com/Remade-With-Rust/rusty_xml/pull/104).
- The workspace is formatted with its `rustfmt.toml` and Clippy-clean under `-D warnings`, and CI enforces both [#99](https://github.com/Remade-With-Rust/rusty_xml/issues/99), [#103](https://github.com/Remade-With-Rust/rusty_xml/pull/103).
- Its own `tests/` now covers its public API [#101](https://github.com/Remade-With-Rust/rusty_xml/issues/101), [#104](https://github.com/Remade-With-Rust/rusty_xml/pull/104).

## [0.11.0](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-xpath-v0.10.6...rusty_xml-xpath-v0.11.0) - 2026-11-28

### Breaking changes

- `xml_xpath_eval_with(expr, ctx, &ParseSettings)` replaces `xml_xpath_eval_interruptible`, with the same results and `XPathError` ([#92](https://github.com/Remade-With-Rust/rusty_xml/issues/92), [#93](https://github.com/Remade-With-Rust/rusty_xml/pull/93)).

## [0.10.5](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-xpath-v0.10.4...rusty_xml-xpath-v0.10.5) - 2026-11-20

### Fixed

- ship LICENSE-MIT, LICENSE-APACHE and NOTICE.md in every published crate

## [0.10.2](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-xpath-v0.10.1...rusty_xml-xpath-v0.10.2) - 2026-11-18

### Other

- push-parse length hint ([#75](https://github.com/Remade-With-Rust/rusty_xml/pull/75)); one tree walk, made cheaper ([#76](https://github.com/Remade-With-Rust/rusty_xml/pull/76))

## [0.9.1](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-xpath-v0.9.0...rusty_xml-xpath-v0.9.1) - 2026-11-14

### Changed

- `xml_xpath_cmp_nodes` now returns libxml2's `xmlXPathCmpNodes` values: 1 when the first node precedes the second, -1 when it follows, 0 for the same node, -2 for a node outside the document or nodes in different trees. 0.9.0 returned the opposite sign. Callers that sort with it, or test `== 1` for "before", should check their order (#38).

### Fixed

- *(xpath)* bound XPath work on deep and large documents (#34, #37, #38, #39, #40)
