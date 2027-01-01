//! Recipes and the rotation of batch-cooked dishes.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use crate::expiry::Location;
use crate::inventory::{
    Category, EmptyName, InventoryError, ProductName, Store, StoreError, check_keeps, normalise,
};
use crate::quantity::{Quantity, QuantityError};

/// A recipe name, trimmed and lower-cased like a product name, because a
/// cooked batch is stored as a product of the same name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RecipeName(String);

impl RecipeName {
    /// # Errors
    /// [`EmptyName`] when `text` is blank.
    pub fn new(text: &str) -> Result<Self, EmptyName> {
        normalise(text).map(RecipeName)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The product a cooked batch of this recipe is stored as.
    #[must_use]
    pub fn as_product(&self) -> ProductName {
        ProductName(self.0.clone())
    }
}

impl fmt::Display for RecipeName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The kinds of cooking a recipe is meant for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tag {
    /// Cooked in a batch and portioned into matlådor.
    Batch,
    /// A simple meal for one.
    Solo,
    /// A course of a dinner party.
    Party,
}

impl Tag {
    /// The stable name used in storage and on the command line.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Tag::Batch => "batch",
            Tag::Solo => "solo",
            Tag::Party => "party",
        }
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A tag name that is not one of the known kinds of cooking.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown tag {0:?}; use batch (matlåda), solo or party (middag)")]
pub struct UnknownTag(pub String);

impl FromStr for Tag {
    type Err = UnknownTag;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text.trim().to_lowercase().as_str() {
            "batch" | "matlåda" | "matlådor" => Ok(Tag::Batch),
            "solo" => Ok(Tag::Solo),
            "party" | "middag" | "bjudning" => Ok(Tag::Party),
            _ => Err(UnknownTag(text.to_owned())),
        }
    }
}

/// An amount of a product a recipe uses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ingredient {
    pub product: ProductName,
    pub quantity: Quantity,
}

/// Why an ingredient could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IngredientError {
    #[error(transparent)]
    Quantity(#[from] QuantityError),
    #[error("{0:?} names no product after the amount, such as \"500 g köttfärs\"")]
    NoProduct(String),
}

impl FromStr for Ingredient {
    type Err = IngredientError;

    /// Parses "500 g köttfärs", "½ tsk salt", or "3 ägg" for three pieces.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let (quantity, rest) = Quantity::parse_prefix_counting(text)?;
        let product = ProductName::new(rest)
            .map_err(|EmptyName| IngredientError::NoProduct(text.to_owned()))?;
        Ok(Ingredient { product, quantity })
    }
}

impl fmt::Display for Ingredient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.quantity, self.product)
    }
}

/// Something worth keeping that cooking a recipe leaves behind, such as the
/// fat from frying bacon. The amount is for one batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Byproduct {
    pub product: ProductName,
    pub quantity: Quantity,
    /// What the product is stored under, unless it is already stored under
    /// another category.
    pub category: Category,
}

impl Byproduct {
    /// Where cooking puts a by-product.
    pub const LOCATION: Location = Location::Fridge;
}

/// Why a by-product could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ByproductError {
    #[error(transparent)]
    Ingredient(#[from] IngredientError),
    #[error("{0:?} names no category in parentheses, such as \"½ dl baconfett (condiments)\"")]
    NoCategory(String),
}

impl FromStr for Byproduct {
    type Err = ByproductError;

    /// Parses an amount, a product and its category: "½ dl baconfett (condiments)".
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let no_category = || ByproductError::NoCategory(text.to_owned());
        let (made, category) = text
            .trim_end()
            .strip_suffix(')')
            .and_then(|text| text.rsplit_once('('))
            .ok_or_else(no_category)?;
        let category = Category::new(category).map_err(|EmptyName| no_category())?;
        let Ingredient { product, quantity } = made.parse()?;
        Ok(Byproduct {
            product,
            quantity,
            category,
        })
    }
}

impl fmt::Display for Byproduct {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} ({})", self.quantity, self.product, self.category)
    }
}

/// A recipe: what it makes, for how many portions, what goes in, and what is
/// left over besides the dish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipe {
    name: RecipeName,
    portions: u32,
    tags: BTreeSet<Tag>,
    ingredients: Vec<Ingredient>,
    byproducts: Vec<Byproduct>,
}

impl Recipe {
    /// # Errors
    /// [`RecipeError::NoPortions`], [`RecipeError::NoTags`],
    /// [`RecipeError::NoIngredients`], or [`RecipeError::DuplicateIngredient`]
    /// when a product is listed twice.
    pub fn new(
        name: RecipeName,
        portions: u32,
        tags: impl IntoIterator<Item = Tag>,
        ingredients: Vec<Ingredient>,
    ) -> Result<Self, RecipeError> {
        let tags: BTreeSet<Tag> = tags.into_iter().collect();
        if portions == 0 {
            return Err(RecipeError::NoPortions);
        }
        if tags.is_empty() {
            return Err(RecipeError::NoTags);
        }
        if ingredients.is_empty() {
            return Err(RecipeError::NoIngredients);
        }
        let mut seen = BTreeSet::new();
        for ingredient in &ingredients {
            if !seen.insert(&ingredient.product) {
                return Err(RecipeError::DuplicateIngredient(ingredient.product.clone()));
            }
        }
        Ok(Recipe {
            name,
            portions,
            tags,
            ingredients,
            byproducts: Vec::new(),
        })
    }

    /// The same recipe, leaving `byproducts` behind.
    ///
    /// # Errors
    /// [`RecipeError::DuplicateByproduct`] when a product is listed twice, or
    /// [`RecipeError::ByproductIsTheDish`] when one has the recipe's name.
    pub fn with_byproducts(self, byproducts: Vec<Byproduct>) -> Result<Self, RecipeError> {
        let dish = self.name.as_product();
        let mut seen = BTreeSet::new();
        for byproduct in &byproducts {
            if byproduct.product == dish {
                return Err(RecipeError::ByproductIsTheDish(dish));
            }
            if !seen.insert(&byproduct.product) {
                return Err(RecipeError::DuplicateByproduct(byproduct.product.clone()));
            }
        }
        Ok(Recipe { byproducts, ..self })
    }

    #[must_use]
    pub fn name(&self) -> &RecipeName {
        &self.name
    }

    #[must_use]
    pub fn portions(&self) -> u32 {
        self.portions
    }

    #[must_use]
    pub fn tags(&self) -> &BTreeSet<Tag> {
        &self.tags
    }

    #[must_use]
    pub fn ingredients(&self) -> &[Ingredient] {
        &self.ingredients
    }

    #[must_use]
    pub fn byproducts(&self) -> &[Byproduct] {
        &self.byproducts
    }

    #[must_use]
    pub fn uses(&self, product: &ProductName) -> bool {
        self.ingredients
            .iter()
            .any(|ingredient| &ingredient.product == product)
    }

    #[must_use]
    pub fn is_batch_dish(&self) -> bool {
        self.tags.contains(&Tag::Batch)
    }
}

/// Why a recipe or rotation change was refused.
#[derive(Debug, thiserror::Error)]
pub enum RecipeError {
    #[error("a recipe makes at least one portion")]
    NoPortions,
    #[error("a recipe needs at least one tag: batch, solo or party")]
    NoTags,
    #[error("a recipe needs at least one ingredient")]
    NoIngredients,
    #[error("{0} is listed twice; give it once with the total amount")]
    DuplicateIngredient(ProductName),
    #[error("the by-product {0} is listed twice; give it once with the total amount")]
    DuplicateByproduct(ProductName),
    #[error("{0} is the dish itself, not a by-product of it")]
    ByproductIsTheDish(ProductName),
    #[error("there is already a recipe called {0}")]
    AlreadyExists(RecipeName),
    #[error("no recipe called {0}")]
    NotFound(RecipeName),
    #[error("{0} is not tagged as a batch dish, so it cannot join the rotation")]
    NotABatchDish(RecipeName),
    #[error("{0} is not in the rotation")]
    NotInRotation(RecipeName),
    #[error(transparent)]
    Inventory(#[from] InventoryError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Where recipes and the rotation are kept.
pub trait RecipeStore {
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn recipe(&self, name: &RecipeName) -> Result<Option<Recipe>, StoreError>;

    /// Every recipe, ordered by name.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn recipes(&self) -> Result<Vec<Recipe>, StoreError>;

    /// Stores a recipe whose name is not yet in use.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    fn insert_recipe(&self, recipe: &Recipe) -> Result<(), StoreError>;

    /// Removes a recipe, and with it its place in the rotation and its
    /// dishes in the current plan. Records of past cooking stay.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    fn remove_recipe(&self, name: &RecipeName) -> Result<(), StoreError>;

    /// The recipes in the rotation, ordered by name.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn rotation(&self) -> Result<Vec<RecipeName>, StoreError>;

    /// Puts a recipe into the rotation or takes it out.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    fn set_in_rotation(&self, name: &RecipeName, in_rotation: bool) -> Result<(), StoreError>;
}

impl<T: RecipeStore + ?Sized> RecipeStore for &T {
    fn recipe(&self, name: &RecipeName) -> Result<Option<Recipe>, StoreError> {
        (**self).recipe(name)
    }
    fn recipes(&self) -> Result<Vec<Recipe>, StoreError> {
        (**self).recipes()
    }
    fn insert_recipe(&self, recipe: &Recipe) -> Result<(), StoreError> {
        (**self).insert_recipe(recipe)
    }
    fn remove_recipe(&self, name: &RecipeName) -> Result<(), StoreError> {
        (**self).remove_recipe(name)
    }
    fn rotation(&self) -> Result<Vec<RecipeName>, StoreError> {
        (**self).rotation()
    }
    fn set_in_rotation(&self, name: &RecipeName, in_rotation: bool) -> Result<(), StoreError> {
        (**self).set_in_rotation(name, in_rotation)
    }
}

/// The recipe and rotation operations every surface drives.
pub struct Cookbook<S> {
    store: S,
}

impl<S: Store + RecipeStore> Cookbook<S> {
    pub fn new(store: S) -> Self {
        Cookbook { store }
    }

    /// # Errors
    /// [`RecipeError::AlreadyExists`] when the name is taken, or
    /// [`RecipeError::Inventory`] when a by-product's category is unknown or
    /// has no shelf life where by-products are put.
    pub fn add(&self, recipe: Recipe) -> Result<Recipe, RecipeError> {
        if self.store.recipe(recipe.name())?.is_some() {
            return Err(RecipeError::AlreadyExists(recipe.name));
        }
        let shelf_lives = self.store.shelf_lives()?;
        for byproduct in &recipe.byproducts {
            check_keeps(&byproduct.category, Byproduct::LOCATION, &shelf_lives)?;
        }
        self.store.insert_recipe(&recipe)?;
        Ok(recipe)
    }

    /// # Errors
    /// [`RecipeError::NotFound`].
    pub fn recipe(&self, name: &RecipeName) -> Result<Recipe, RecipeError> {
        self.store
            .recipe(name)?
            .ok_or_else(|| RecipeError::NotFound(name.clone()))
    }

    /// Every recipe, or those with `tag`, ordered by name.
    ///
    /// # Errors
    /// A store failure.
    pub fn list(&self, tag: Option<Tag>) -> Result<Vec<Recipe>, RecipeError> {
        let mut recipes = self.store.recipes()?;
        if let Some(tag) = tag {
            recipes.retain(|recipe| recipe.tags.contains(&tag));
        }
        Ok(recipes)
    }

    /// # Errors
    /// [`RecipeError::NotFound`].
    pub fn remove(&self, name: &RecipeName) -> Result<Recipe, RecipeError> {
        let recipe = self.recipe(name)?;
        self.store.remove_recipe(name)?;
        Ok(recipe)
    }

    /// The batch dishes currently in the rotation, ordered by name.
    ///
    /// # Errors
    /// A store failure.
    pub fn rotation(&self) -> Result<Vec<RecipeName>, RecipeError> {
        Ok(self.store.rotation()?)
    }

    /// # Errors
    /// [`RecipeError::NotFound`] or [`RecipeError::NotABatchDish`].
    pub fn add_to_rotation(&self, name: &RecipeName) -> Result<(), RecipeError> {
        if !self.recipe(name)?.is_batch_dish() {
            return Err(RecipeError::NotABatchDish(name.clone()));
        }
        Ok(self.store.set_in_rotation(name, true)?)
    }

    /// # Errors
    /// [`RecipeError::NotInRotation`].
    pub fn remove_from_rotation(&self, name: &RecipeName) -> Result<(), RecipeError> {
        if !self.store.rotation()?.contains(name) {
            return Err(RecipeError::NotInRotation(name.clone()));
        }
        Ok(self.store.set_in_rotation(name, false)?)
    }
}
