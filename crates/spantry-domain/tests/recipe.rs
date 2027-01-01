use spantry_domain::inventory::{Category, ProductName};
use spantry_domain::recipe::{Byproduct, Ingredient, Recipe, RecipeError, RecipeName, Tag};

fn ingredient(text: &str) -> Ingredient {
    text.parse().unwrap()
}

#[test]
fn an_ingredient_is_an_amount_followed_by_a_product() {
    let parsed = ingredient("500 g Köttfärs");

    assert_eq!(parsed.quantity, "500 g".parse().unwrap());
    assert_eq!(parsed.product, ProductName::new("köttfärs").unwrap());
}

#[test]
fn an_ingredient_without_a_product_is_refused() {
    assert!("500 g".parse::<Ingredient>().is_err());
    assert!("köttfärs".parse::<Ingredient>().is_err());
}

fn chili(
    portions: u32,
    tags: Vec<Tag>,
    ingredients: Vec<Ingredient>,
) -> Result<Recipe, RecipeError> {
    Recipe::new(
        RecipeName::new("Chili").unwrap(),
        portions,
        tags,
        ingredients,
    )
}

#[test]
fn a_recipe_needs_portions_a_tag_and_ingredients() {
    let mince = || vec![ingredient("500 g köttfärs")];

    assert!(chili(6, vec![Tag::Batch], mince()).is_ok());
    assert!(matches!(
        chili(0, vec![Tag::Batch], mince()),
        Err(RecipeError::NoPortions)
    ));
    assert!(matches!(
        chili(6, vec![], mince()),
        Err(RecipeError::NoTags)
    ));
    assert!(matches!(
        chili(6, vec![Tag::Batch], vec![]),
        Err(RecipeError::NoIngredients)
    ));
}

#[test]
fn a_product_appears_once_per_recipe() {
    let result = chili(
        6,
        vec![Tag::Batch],
        vec![ingredient("1 msk smör"), ingredient("50 g Smör")],
    );

    assert!(matches!(result, Err(RecipeError::DuplicateIngredient(_))));
}

#[test]
fn tags_parse_from_english_and_swedish_names() {
    for (text, tag) in [
        ("batch", Tag::Batch),
        ("matlåda", Tag::Batch),
        ("solo", Tag::Solo),
        ("party", Tag::Party),
        ("middag", Tag::Party),
    ] {
        assert_eq!(text.parse::<Tag>(), Ok(tag), "{text}");
    }
}

#[test]
fn a_counted_ingredient_may_leave_out_st() {
    assert_eq!(ingredient("3 ägg"), ingredient("3 st ägg"));
    assert_eq!(ingredient("2 gul lök"), ingredient("2 st gul lök"));
}

#[test]
fn a_byproduct_is_an_amount_a_product_and_its_category() {
    let parsed: Byproduct = "½ dl Baconfett (Condiments)".parse().unwrap();

    assert_eq!(parsed.quantity, "50 ml".parse().unwrap());
    assert_eq!(parsed.product, ProductName::new("baconfett").unwrap());
    assert_eq!(parsed.category, Category::new("condiments").unwrap());
    assert_eq!(parsed.to_string().parse::<Byproduct>().unwrap(), parsed);
}

#[test]
fn a_byproduct_without_a_category_is_refused() {
    for text in ["½ dl baconfett", "½ dl baconfett ()", "½ dl (condiments)"] {
        assert!(text.parse::<Byproduct>().is_err(), "{text}");
    }
}

#[test]
fn a_recipe_refuses_a_repeated_byproduct_and_itself_as_one() {
    let with = |byproducts: &[&str]| {
        Recipe::new(
            RecipeName::new("Bacon").unwrap(),
            2,
            [Tag::Solo],
            vec![ingredient("140 g sidfläsk")],
        )
        .unwrap()
        .with_byproducts(
            byproducts
                .iter()
                .map(|text| text.parse().unwrap())
                .collect(),
        )
    };

    assert!(matches!(
        with(&["1 dl fett (meat)", "2 dl fett (meat)"]),
        Err(RecipeError::DuplicateByproduct(_))
    ));
    assert!(matches!(
        with(&["1 dl bacon (meat)"]),
        Err(RecipeError::ByproductIsTheDish(_))
    ));
}
