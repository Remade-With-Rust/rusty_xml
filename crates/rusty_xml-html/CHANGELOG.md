# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.11.5](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-html-v0.11.4...rusty_xml-html-v0.11.5) - 2027-01-01

### Fixed

- The interrupt is polled inside long comments, text, raw text and attribute values, and in the passes in front of the parser. 64 MiB inputs that ran up to 1.3 s past a deadline stop within a few ms ([#117](https://github.com/Remade-With-Rust/rusty_xml/issues/117), [#119](https://github.com/Remade-With-Rust/rusty_xml/pull/119)).

### Performance

- HTML runs 3.3% fewer instructions on small pages. Long runs of `&amp;` take a ninth of the time ([#119](https://github.com/Remade-With-Rust/rusty_xml/pull/119)).
- Slower: an HTML script of several MiB whose only NUL is at its end, by about a fifth ([#119](https://github.com/Remade-With-Rust/rusty_xml/pull/119)).

## [0.11.4](https://github.com/Remade-With-Rust/rusty_xml/compare/rusty_xml-html-v0.11.3...rusty_xml-html-v0.11.4) - 2026-12-30

### Added

- `html_sax_parse_memory` and `html_sax_parse_memory_with`: SAX events for HTML, with the tree or, under `XML_PARSE_NO_TREE`, without one ([#111](https://github.com/Remade-With-Rust/rusty_xml/issues/111), [#115](https://github.com/Remade-With-Rust/rusty_xml/pull/115)).
- `max_nodes` and `max_attributes` stop the parse, keep the tree and record error 114 in its warnings ([#110](https://github.com/Remade-With-Rust/rusty_xml/issues/110), [#115](https://github.com/Remade-With-Rust/rusty_xml/pull/115)).

### Fixed

- `HTML_PARSE_IGNORE_ENC` was lost after a tag or attribute name that holds non-ASCII or passes 4 KiB ([#113](https://github.com/Remade-With-Rust/rusty_xml/issues/113), [#114](https://github.com/Remade-With-Rust/rusty_xml/pull/114)).
- An interrupt that fires during the last tokens now fails the parse with error 111 instead of returning `Ok`, and long attribute lists are polled ([#109](https://github.com/Remade-With-Rust/rusty_xml/issues/109), [#114](https://github.com/Remade-With-Rust/rusty_xml/pull/114)).
- Time grew quadratically when a tag with many attributes repeated one ([#112](https://github.com/Remade-With-Rust/rusty_xml/issues/112), [#114](https://github.com/Remade-With-Rust/rusty_xml/pull/114)).

### Performance

- HTML parsing runs 31.5% fewer instructions on larger pages and 3.6% fewer on small ones ([#116](https://github.com/Remade-With-Rust/rusty_xml/pull/116)).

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

