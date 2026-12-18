use spantry_domain::conversion::{Conversion, ConversionError, convert};
use spantry_domain::quantity::{Dimension, Quantity};

fn q(text: &str) -> Quantity {
    text.parse().unwrap()
}

fn egg() -> Conversion {
    Conversion::new(q("1 st"), q("60 g")).unwrap()
}

#[test]
fn a_quantity_already_in_the_wanted_dimension_is_unchanged() {
    assert_eq!(convert(q("3 st"), Dimension::Count, &[]), Ok(q("3 st")));
}

#[test]
fn a_conversion_applies_in_the_direction_it_was_given() {
    assert_eq!(
        convert(q("3 st"), Dimension::Mass, &[egg()]),
        Ok(q("180 g"))
    );
}

#[test]
fn a_conversion_applies_in_reverse_too() {
    assert_eq!(
        convert(q("90 g"), Dimension::Count, &[egg()]),
        Ok(q("1,5 st"))
    );
}

#[test]
fn without_a_matching_conversion_the_result_is_an_error_not_a_guess() {
    let result = convert(q("2 dl"), Dimension::Mass, &[egg()]);

    assert_eq!(
        result,
        Err(ConversionError::Missing {
            from: Dimension::Volume,
            to: Dimension::Mass
        })
    );
}

#[test]
fn a_conversion_must_link_two_different_dimensions() {
    assert_eq!(
        Conversion::new(q("1 dl"), q("2 dl")),
        Err(ConversionError::SameDimension(Dimension::Volume))
    );
}
