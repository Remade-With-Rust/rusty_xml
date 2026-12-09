//! rusty_xml-alloc (#101): the seam installs as a program's global allocator,
//! which is the one thing it is for, and that program allocates through it.

#[global_allocator]
static ALLOC: rusty_xml_alloc::Allocator = rusty_xml_alloc::NEW;

#[test]
fn it_serves_a_program_as_its_global_allocator() {
    let mut v: Vec<String> = Vec::new();
    for i in 0..10_000 {
        v.push(format!("item {i}"));
    }
    v.truncate(10);
    v.shrink_to_fit();
    assert_eq!(v.len(), 10);
    assert_eq!(v[9], "item 9");
    let big = vec![7u8; 8 << 20];
    assert!(big.iter().all(|&b| b == 7));
}

#[test]
fn the_seam_names_itself() {
    assert_eq!(rusty_xml_alloc::SEAM, "rusty_xml-alloc");
}
