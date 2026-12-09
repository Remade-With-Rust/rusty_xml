# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.11.2](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-xpath-v0.11.1...rusty_xml-xpath-v0.11.2) - 2026-12-09

### Fixed

- the workspace's Clippy warnings ([#99](https://github.com/Remade-With-Rust/rusty_xml/pull/99))

### Other

- every published crate tests its own API (#101, #102)
- *(xpath)* say what an unregistered prefix matches ([#101](https://github.com/Remade-With-Rust/rusty_xml/pull/101))
- formatting, Clippy and minimum-Rust-version checks ([#99](https://github.com/Remade-With-Rust/rusty_xml/pull/99))
- cargo fmt --all ([#99](https://github.com/Remade-With-Rust/rusty_xml/pull/99))
- one README, packaged by every published crate ([#100](https://github.com/Remade-With-Rust/rusty_xml/pull/100))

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
