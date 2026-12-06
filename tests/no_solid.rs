//! A file with no solid or shell is refused as having no shape with faces; when it carries PMI,
//! the refusal still says so, in haecceity's words (quiddity 0.7.1, #457). Fixtures from
//! quiddity's `tests/fixtures/ap242/no-solid` (its README).

mod common;

use specify_pmi::part::{LoadError, load};

#[test]
fn a_file_with_pmi_and_no_solid_says_it_carries_pmi() {
    let path = common::fixtures().join("no-solid/pmi_no_solid.stp");
    let Err(error) = load(&path, None) else {
        panic!("loaded a file with no solid");
    };
    assert!(
        matches!(&error, LoadError::NoFaces { more: Some(_), .. }),
        "{error:?}"
    );
    let said = error.to_string();
    assert!(said.contains("no shape with faces"), "{said}");
    assert!(said.contains("PMI"), "{said}");
}

#[test]
fn the_same_dimensions_on_a_solid_load() {
    let path = common::fixtures().join("no-solid/pmi_no_solid_control.step.gz");
    load(&path, None).unwrap();
}
