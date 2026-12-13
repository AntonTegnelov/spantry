//! Commands for recipes and the rotation.

use std::fmt::Write;

use clap::Subcommand;
use spantry_domain::recipe::{Cookbook, Ingredient, Recipe, RecipeName, RecipeStore, Tag};

use crate::Failure;
use crate::render::table;

#[derive(Subcommand)]
pub enum RecipeCommand {
    /// Add a recipe, such as
    /// `recipe add chili -p 6 -t batch -i "500 g köttfärs" -i "2 st gul lök"`.
    Add {
        name: String,
        /// How many portions one batch makes.
        #[arg(long, short)]
        portions: u32,
        /// What kind of cooking it is for: batch (matlåda), solo or party (middag).
        #[arg(long = "tag", short, required = true)]
        tags: Vec<Tag>,
        /// One ingredient as an amount and a product, such as "½ tsk salt".
        #[arg(long = "ingredient", short, required = true)]
        ingredients: Vec<Ingredient>,
    },
    /// List the recipes, or those with one tag.
    List {
        #[arg(long, short)]
        tag: Option<Tag>,
    },
    /// Show a recipe with its ingredients.
    Show { name: String },
    /// Remove a recipe.
    Remove { name: String },
}

#[derive(Subcommand)]
pub enum RotationCommand {
    /// Show the batch dishes in the rotation.
    List,
    /// Put a batch dish into the rotation.
    Add { name: String },
    /// Take a dish out of the rotation.
    Remove { name: String },
}

pub fn execute_recipe<S: RecipeStore>(
    cookbook: &Cookbook<S>,
    command: RecipeCommand,
) -> Result<String, Failure> {
    Ok(match command {
        RecipeCommand::Add {
            name,
            portions,
            tags,
            ingredients,
        } => {
            let recipe = Recipe::new(RecipeName::new(&name)?, portions, tags, ingredients)?;
            format!("Added {}", render_recipe(&cookbook.add(recipe)?))
        }
        RecipeCommand::List { tag } => render_recipes(&cookbook.list(tag)?),
        RecipeCommand::Show { name } => render_recipe(&cookbook.recipe(&RecipeName::new(&name)?)?),
        RecipeCommand::Remove { name } => {
            let removed = cookbook.remove(&RecipeName::new(&name)?)?;
            format!("Removed {}\n", removed.name())
        }
    })
}

pub fn execute_rotation<S: RecipeStore>(
    cookbook: &Cookbook<S>,
    command: RotationCommand,
) -> Result<String, Failure> {
    Ok(match command {
        RotationCommand::List => {
            let rotation = cookbook.rotation()?;
            if rotation.is_empty() {
                "The rotation is empty.\n".to_owned()
            } else {
                rotation
                    .iter()
                    .map(|name| name.to_string() + "\n")
                    .collect()
            }
        }
        RotationCommand::Add { name } => {
            let name = RecipeName::new(&name)?;
            cookbook.add_to_rotation(&name)?;
            format!("{name} is in the rotation\n")
        }
        RotationCommand::Remove { name } => {
            let name = RecipeName::new(&name)?;
            cookbook.remove_from_rotation(&name)?;
            format!("{name} is out of the rotation\n")
        }
    })
}

fn tag_list(recipe: &Recipe) -> String {
    recipe
        .tags()
        .iter()
        .map(|tag| tag.name())
        .collect::<Vec<_>>()
        .join(", ")
}

fn render_recipe(recipe: &Recipe) -> String {
    let mut output = format!(
        "{} ({} portions; {})\n",
        recipe.name(),
        recipe.portions(),
        tag_list(recipe)
    );
    for ingredient in recipe.ingredients() {
        writeln!(output, "  {ingredient}").expect("writing to a String cannot fail");
    }
    output
}

fn render_recipes(recipes: &[Recipe]) -> String {
    if recipes.is_empty() {
        return "No recipes.\n".to_owned();
    }
    let rows: Vec<[String; 4]> = recipes
        .iter()
        .map(|recipe| {
            [
                recipe.name().to_string(),
                recipe.portions().to_string(),
                tag_list(recipe),
                recipe.ingredients().len().to_string(),
            ]
        })
        .collect();
    table(["recipe", "portions", "tags", "ingredients"], &rows)
}
