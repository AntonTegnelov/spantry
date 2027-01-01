use spantry_domain::inventory::InventoryError;
use spantry_domain::recipe::{Cookbook, Ingredient, Recipe, RecipeError, RecipeName, Tag};
use spantry_sqlite::SqliteStore;

fn name(text: &str) -> RecipeName {
    RecipeName::new(text).unwrap()
}

fn recipe(title: &str, tags: Vec<Tag>) -> Recipe {
    let ingredients: Vec<Ingredient> = ["500 g köttfärs", "2 st gul lök", "½ tsk salt"]
        .iter()
        .map(|text| text.parse().unwrap())
        .collect();
    Recipe::new(name(title), 6, tags, ingredients).unwrap()
}

fn cookbook() -> Cookbook<SqliteStore> {
    Cookbook::new(SqliteStore::open_in_memory().unwrap())
}

#[test]
fn a_saved_recipe_reads_back_unchanged() {
    let cookbook = cookbook();
    let chili = recipe("Chili", vec![Tag::Batch, Tag::Solo]);

    cookbook.add(chili.clone()).unwrap();

    assert_eq!(cookbook.recipe(&name("chili")).unwrap(), chili);
}

#[test]
fn recipes_are_listed_by_name_and_filtered_by_tag() {
    let cookbook = cookbook();
    cookbook.add(recipe("Lasagne", vec![Tag::Batch])).unwrap();
    cookbook.add(recipe("Chili", vec![Tag::Batch])).unwrap();
    cookbook
        .add(recipe("Pilgrimsmussla", vec![Tag::Party]))
        .unwrap();

    let all: Vec<String> = cookbook
        .list(None)
        .unwrap()
        .iter()
        .map(|r| r.name().to_string())
        .collect();
    let batch: Vec<String> = cookbook
        .list(Some(Tag::Batch))
        .unwrap()
        .iter()
        .map(|r| r.name().to_string())
        .collect();

    assert_eq!(all, ["chili", "lasagne", "pilgrimsmussla"]);
    assert_eq!(batch, ["chili", "lasagne"]);
}

#[test]
fn a_recipe_name_is_used_once() {
    let cookbook = cookbook();
    cookbook.add(recipe("Chili", vec![Tag::Batch])).unwrap();

    let again = cookbook.add(recipe("chili", vec![Tag::Solo]));

    assert!(matches!(again, Err(RecipeError::AlreadyExists(_))));
}

#[test]
fn only_batch_dishes_join_the_rotation() {
    let cookbook = cookbook();
    cookbook.add(recipe("Chili", vec![Tag::Batch])).unwrap();
    cookbook
        .add(recipe("Pilgrimsmussla", vec![Tag::Party]))
        .unwrap();

    cookbook.add_to_rotation(&name("chili")).unwrap();
    let refused = cookbook.add_to_rotation(&name("pilgrimsmussla"));

    assert!(matches!(refused, Err(RecipeError::NotABatchDish(_))));
    assert_eq!(cookbook.rotation().unwrap(), vec![name("chili")]);
}

#[test]
fn removing_a_recipe_takes_it_out_of_the_rotation() {
    let cookbook = cookbook();
    cookbook.add(recipe("Chili", vec![Tag::Batch])).unwrap();
    cookbook.add_to_rotation(&name("chili")).unwrap();

    cookbook.remove(&name("chili")).unwrap();

    assert_eq!(cookbook.rotation().unwrap(), vec![]);
    assert!(matches!(
        cookbook.recipe(&name("chili")),
        Err(RecipeError::NotFound(_))
    ));
}

#[test]
fn a_dish_can_leave_the_rotation() {
    let cookbook = cookbook();
    cookbook.add(recipe("Chili", vec![Tag::Batch])).unwrap();
    cookbook.add_to_rotation(&name("chili")).unwrap();

    cookbook.remove_from_rotation(&name("chili")).unwrap();

    assert_eq!(cookbook.rotation().unwrap(), vec![]);
}

#[test]
fn a_recipe_reads_back_with_its_byproducts() {
    let cookbook = cookbook();
    let chili = recipe("Chili", vec![Tag::Batch])
        .with_byproducts(vec!["½ dl baconfett (condiments)".parse().unwrap()])
        .unwrap();

    cookbook.add(chili.clone()).unwrap();

    assert_eq!(cookbook.recipe(&name("chili")).unwrap(), chili);
}

#[test]
fn a_byproduct_needs_a_category_that_keeps_in_the_fridge() {
    let cookbook = cookbook();
    let with = |byproduct: &str| {
        recipe("Chili", vec![Tag::Batch])
            .with_byproducts(vec![byproduct.parse().unwrap()])
            .unwrap()
    };

    let unknown = cookbook.add(with("½ dl baconfett (fett)"));
    let pantry_only = cookbook.add(with("1 dl ströbröd (dry goods)"));

    assert!(matches!(
        unknown,
        Err(RecipeError::Inventory(
            InventoryError::UnknownCategory { .. }
        ))
    ));
    assert!(matches!(
        pantry_only,
        Err(RecipeError::Inventory(
            InventoryError::MissingShelfLife { .. }
        ))
    ));
}
