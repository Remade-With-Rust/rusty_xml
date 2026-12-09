//! rusty_xml-sax's own API (#101): the recorder and its xmllint-style debug
//! dump. The expected lines are `xmllint --sax` 2.15.3 on
//! `<r a="1">hi<!--c--></r>`. No parser is used here: the parser depends on
//! this crate, so the handler is driven directly.

use rusty_xml_sax::{event_to_xmllint_debug, NullSax, SaxAttr, SaxEvent, SaxHandler, SaxRecorder};

const INPUT: &[u8] = b"<r a=\"1\">hi<!--c--></r>";

/// The calls a parser makes for INPUT.
fn drive(h: &mut dyn SaxHandler) {
    h.set_document_locator();
    h.start_document();
    let a = SaxAttr {
        local: "a".into(),
        prefix: None,
        uri: None,
        value: "1".into(),
        value_input_off: Some(6),
    };
    h.start_element_ns("r", None, None, &[], &[a], 0);
    h.characters("hi");
    h.comment("c");
    h.end_element_ns("r", None, None);
    h.end_document();
}

#[test]
fn the_recorder_keeps_every_event_in_order() {
    let mut rec = SaxRecorder::new();
    drive(&mut rec);
    assert_eq!(rec.events.len(), 7);
    assert_eq!(rec.events[0], SaxEvent::SetDocumentLocator);
    assert_eq!(rec.events[3], SaxEvent::Characters { data: "hi".into() });
    assert_eq!(rec.events[4], SaxEvent::Comment("c".into()));
}

#[test]
fn the_debug_dump_matches_xmllint() {
    let mut rec = SaxRecorder::new();
    drive(&mut rec);
    let want = "SAX.setDocumentLocator()\n\
                SAX.startDocument()\n\
                SAX.startElementNs(r, NULL, NULL, 0, 1, 0, a='1\">h...', 1)\n\
                SAX.characters(hi, 2)\n\
                SAX.comment(c)\n\
                SAX.endElementNs(r, NULL, NULL)\n\
                SAX.endDocument()\n";
    assert_eq!(rec.to_xmllint_debug(INPUT), want);
    assert_eq!(
        event_to_xmllint_debug(&SaxEvent::Characters { data: "hi".into() }, INPUT),
        "SAX.characters(hi, 2)\n"
    );
}

#[test]
fn the_null_handler_accepts_everything() {
    drive(&mut NullSax);
    assert!(!NullSax.stop_requested());
}
