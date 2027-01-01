//! The recipe and rotation tables.

use rusqlite::{OptionalExtension, params};
use spantry_domain::inventory::{Category, ProductName, StoreError};
use spantry_domain::recipe::{Byproduct, Ingredient, Recipe, RecipeName, RecipeStore, Tag};

use crate::{SqliteStore, boxed, corrupt, name, quantity, thousandths};

impl SqliteStore {
    fn read_recipe(&self, recipe_name: &str, portions: i64) -> Result<Recipe, StoreError> {
        let mut tags = self
            .connection
            .prepare("SELECT tag FROM recipe_tags WHERE recipe = ?1 ORDER BY tag")
            .map_err(boxed)?;
        let tags = tags
            .query_map(params![recipe_name], |row| row.get::<_, String>(0))
            .map_err(boxed)?
            .map(|tag| {
                let tag = tag.map_err(boxed)?;
                tag.parse::<Tag>().map_err(|_| corrupt("tag", &tag))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut ingredients = self
            .connection
            .prepare(
                "SELECT product, unit, thousandths FROM ingredients \
                 WHERE recipe = ?1 ORDER BY position",
            )
            .map_err(boxed)?;
        let ingredients = ingredients
            .query_map(params![recipe_name], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get(2)?,
                ))
            })
            .map_err(boxed)?
            .map(|row| {
                let (product, unit, amount) = row.map_err(boxed)?;
                Ok(Ingredient {
                    product: name("product", &product, ProductName::new)?,
                    quantity: quantity(&unit, amount)?,
                })
            })
            .collect::<Result<Vec<_>, StoreError>>()?;
        let byproducts = self.read_byproducts(recipe_name)?;
        let portions = u32::try_from(portions).map_err(|_| corrupt("portions", &portions))?;
        Recipe::new(
            name("recipe", recipe_name, RecipeName::new)?,
            portions,
            tags,
            ingredients,
        )
        .and_then(|recipe| recipe.with_byproducts(byproducts))
        .map_err(|error| corrupt("recipe", &format!("{recipe_name}: {error}")))
    }

    fn read_byproducts(&self, recipe_name: &str) -> Result<Vec<Byproduct>, StoreError> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT product, category, unit, thousandths FROM byproducts \
                 WHERE recipe = ?1 ORDER BY position",
            )
            .map_err(boxed)?;
        statement
            .query_map(params![recipe_name], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get(3)?,
                ))
            })
            .map_err(boxed)?
            .map(|row| {
                let (product, category, unit, amount) = row.map_err(boxed)?;
                Ok(Byproduct {
                    product: name("product", &product, ProductName::new)?,
                    quantity: quantity(&unit, amount)?,
                    category: name("category", &category, Category::new)?,
                })
            })
            .collect()
    }
}

impl RecipeStore for SqliteStore {
    fn recipe(&self, recipe_name: &RecipeName) -> Result<Option<Recipe>, StoreError> {
        let portions: Option<i64> = self
            .connection
            .query_row(
                "SELECT portions FROM recipes WHERE name = ?1",
                params![recipe_name.as_str()],
                |row| row.get(0),
            )
            .optional()
            .map_err(boxed)?;
        portions
            .map(|portions| self.read_recipe(recipe_name.as_str(), portions))
            .transpose()
    }

    fn recipes(&self) -> Result<Vec<Recipe>, StoreError> {
        let mut statement = self
            .connection
            .prepare("SELECT name, portions FROM recipes ORDER BY name")
            .map_err(boxed)?;
        let rows = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .map_err(boxed)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(boxed)?;
        rows.into_iter()
            .map(|(recipe_name, portions)| self.read_recipe(&recipe_name, portions))
            .collect()
    }

    fn insert_recipe(&self, recipe: &Recipe) -> Result<(), StoreError> {
        self.in_savepoint(|| {
            self.connection
                .execute(
                    "INSERT INTO recipes (name, portions) VALUES (?1, ?2)",
                    params![recipe.name().as_str(), recipe.portions()],
                )
                .map_err(boxed)?;
            for tag in recipe.tags() {
                self.connection
                    .execute(
                        "INSERT INTO recipe_tags (recipe, tag) VALUES (?1, ?2)",
                        params![recipe.name().as_str(), tag.name()],
                    )
                    .map_err(boxed)?;
            }
            for (position, ingredient) in (0i64..).zip(recipe.ingredients()) {
                self.connection
                    .execute(
                        "INSERT INTO ingredients (recipe, position, product, unit, thousandths) \
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![
                            recipe.name().as_str(),
                            position,
                            ingredient.product.as_str(),
                            ingredient.quantity.dimension().base_unit(),
                            thousandths(ingredient.quantity)?
                        ],
                    )
                    .map_err(boxed)?;
            }
            for (position, byproduct) in (0i64..).zip(recipe.byproducts()) {
                self.connection
                    .execute(
                        "INSERT INTO byproducts \
                         (recipe, position, product, category, unit, thousandths) \
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![
                            recipe.name().as_str(),
                            position,
                            byproduct.product.as_str(),
                            byproduct.category.as_str(),
                            byproduct.quantity.dimension().base_unit(),
                            thousandths(byproduct.quantity)?
                        ],
                    )
                    .map_err(boxed)?;
            }
            Ok(())
        })
    }

    fn remove_recipe(&self, recipe_name: &RecipeName) -> Result<(), StoreError> {
        self.in_savepoint(|| {
            self.connection
                .execute(
                    "DELETE FROM planned_cooking WHERE recipe = ?1",
                    params![recipe_name.as_str()],
                )
                .map_err(boxed)?;
            self.connection
                .execute(
                    "DELETE FROM recipes WHERE name = ?1",
                    params![recipe_name.as_str()],
                )
                .map_err(boxed)?;
            Ok(())
        })
    }

    fn rotation(&self) -> Result<Vec<RecipeName>, StoreError> {
        let mut statement = self
            .connection
            .prepare("SELECT recipe FROM rotation ORDER BY recipe")
            .map_err(boxed)?;
        let rows = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(boxed)?;
        rows.map(|row| name("recipe", &row.map_err(boxed)?, RecipeName::new))
            .collect()
    }

    fn set_in_rotation(
        &self,
        recipe_name: &RecipeName,
        in_rotation: bool,
    ) -> Result<(), StoreError> {
        let sql = if in_rotation {
            "INSERT OR IGNORE INTO rotation (recipe) VALUES (?1)"
        } else {
            "DELETE FROM rotation WHERE recipe = ?1"
        };
        self.connection
            .execute(sql, params![recipe_name.as_str()])
            .map_err(boxed)?;
        Ok(())
    }
}
