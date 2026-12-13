use spantry_domain::quantity::{Quantity, QuantityError};

fn q(text: &str) -> Quantity {
    text.parse().unwrap()
}

#[test]
fn parses_swedish_units_into_their_base_unit() {
    let cases = [
        ("1,5 l", q("1500 ml")),
        ("1.5l", q("15 dl")),
        ("2 dl", q("200 ml")),
        ("3 msk", q("45 ml")),
        ("2 tsk", q("10 ml")),
        ("1 krm", q("1 ml")),
        ("1 kg", q("1000 g")),
        ("2 hg", q("200 g")),
        ("12 st", q("12 st")),
    ];

    for (text, expected) in cases {
        assert_eq!(q(text), expected, "{text}");
    }
}

#[test]
fn displays_in_the_largest_unit_that_reads_naturally() {
    let cases = [
        ("1500 ml", "1,5 l"),
        ("200 ml", "2 dl"),
        ("15 ml", "15 ml"),
        ("1000 g", "1 kg"),
        ("250 g", "250 g"),
        ("1250 g", "1,25 kg"),
        ("3 st", "3 st"),
    ];

    for (text, shown) in cases {
        assert_eq!(q(text).to_string(), shown, "{text}");
    }
}

#[test]
fn rejects_text_that_is_not_an_amount_and_a_known_unit() {
    for text in ["", "abc", "2", "2 cups", "-1 l", "1,2,3 l", "0,0001 l"] {
        assert!(text.parse::<Quantity>().is_err(), "{text:?} parsed");
    }
}

#[test]
fn subtracting_within_a_dimension_leaves_the_remainder() {
    let left = q("1,5 l").checked_sub(q("2 dl"));

    assert_eq!(left, Ok(q("13 dl")));
}

#[test]
fn subtracting_across_dimensions_is_an_error_not_a_guess() {
    let result = q("12 st").checked_sub(q("100 g"));

    assert!(matches!(
        result,
        Err(QuantityError::DimensionMismatch { .. })
    ));
}

#[test]
fn subtracting_more_than_is_there_is_an_error() {
    let result = q("2 dl").checked_sub(q("3 dl"));

    assert!(matches!(result, Err(QuantityError::NotEnough { .. })));
}

#[test]
fn units_are_matched_regardless_of_case() {
    assert_eq!(q("1 L"), q("1 l"));
    assert_eq!(q("2 St"), q("2 st"));
}

#[test]
fn a_zero_amount_is_not_a_quantity_of_food() {
    for text in ["0 l", "0,0 g", "0 st"] {
        assert_eq!(
            text.parse::<Quantity>(),
            Err(QuantityError::Zero(text.to_owned())),
            "{text}"
        );
    }
}
