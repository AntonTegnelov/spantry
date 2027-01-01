//! Commands for cooking and the meal plan.

use std::fmt::Write;

use chrono::NaiveDate;
use clap::{Args, Subcommand};
use spantry_domain::inventory::{Category, Clock, Store};
use spantry_domain::kitchen::{
    CookRequest, Cooked, DEFAULT_PLAN_DAYS, Demand, Kitchen, MissingReason, Plan, PlanStore,
    ShoppingList, StoredByproduct,
};
use spantry_domain::recipe::{RecipeName, RecipeStore};

use crate::Failure;
use crate::render::table;

/// Record that a dish was cooked today.
#[derive(Args)]
pub struct CookArgs {
    recipe: String,
    /// How many batches of the recipe were cooked.
    #[arg(long, short, default_value_t = 1)]
    batches: u32,
    /// How many portions go into the freezer; the rest go into the fridge.
    #[arg(long, short, default_value_t = 0)]
    freeze: u32,
}

#[derive(Subcommand)]
pub enum PlanCommand {
    /// Plan the cooking for the coming days and save it as the current plan.
    New {
        /// How many portions are needed, such as 5 lunches and 5 dinners: 10.
        #[arg(long, short)]
        portions: u32,
        /// How many days the portions cover.
        #[arg(long, short, default_value_t = DEFAULT_PLAN_DAYS)]
        days: u32,
        /// The first day, as YYYY-MM-DD. Defaults to today.
        #[arg(long, short)]
        start: Option<NaiveDate>,
    },
    /// Show the current plan.
    Show,
}

pub fn execute_cook<S: Store + RecipeStore + PlanStore, C: Clock>(
    kitchen: &Kitchen<S, C>,
    args: &CookArgs,
) -> Result<String, Failure> {
    let cooked = kitchen.cook(&CookRequest {
        recipe: RecipeName::new(&args.recipe)?,
        batches: args.batches,
        freeze: args.freeze,
    })?;
    Ok(render_cooked(&cooked))
}

pub fn execute_plan<S: Store + RecipeStore + PlanStore, C: Clock>(
    kitchen: &Kitchen<S, C>,
    today: NaiveDate,
    command: &PlanCommand,
) -> Result<String, Failure> {
    Ok(match command {
        &PlanCommand::New {
            portions,
            days,
            start,
        } => render_plan(&kitchen.plan(Demand {
            start: start.unwrap_or(today),
            days,
            portions,
        })?),
        PlanCommand::Show => match kitchen.current_plan()? {
            Some(plan) => render_plan(&plan),
            None => "No plan yet; make one with `spantry plan new --portions N`.\n".to_owned(),
        },
    })
}

pub fn execute_shop<S: Store + RecipeStore + PlanStore, C: Clock>(
    kitchen: &Kitchen<S, C>,
) -> Result<String, Failure> {
    Ok(render_shopping_list(&kitchen.shopping_list()?))
}

fn render_shopping_list(list: &ShoppingList) -> String {
    if list.entries.is_empty() {
        return "Nothing to buy for the plan.\n".to_owned();
    }
    let mut output = String::new();
    let mut group: Option<Option<&Category>> = None;
    for entry in &list.entries {
        let category = entry.category.as_ref();
        if group != Some(category) {
            let heading = category.map_or("(no category)", Category::as_str);
            writeln!(output, "{heading}").expect("writing to a String cannot fail");
            group = Some(category);
        }
        let note = if entry.held_in_another_unit {
            " (some in stock in another unit; add a conversion to count it)"
        } else {
            ""
        };
        writeln!(output, "  {} {}{note}", entry.quantity, entry.product)
            .expect("writing to a String cannot fail");
    }
    output
}

pub fn render_rotation(rotation: &[(RecipeName, Option<NaiveDate>)]) -> String {
    if rotation.is_empty() {
        return "The rotation is empty.\n".to_owned();
    }
    let rows: Vec<[String; 2]> = rotation
        .iter()
        .map(|(name, last)| {
            [
                name.to_string(),
                last.map_or_else(|| "never".to_owned(), |day| day.to_string()),
            ]
        })
        .collect();
    table(["dish", "last cooked"], &rows)
}

fn render_cooked(cooked: &Cooked) -> String {
    let session = &cooked.session;
    let mut output = format!(
        "Cooked {} ({} portions)\n",
        session.recipe, session.portions
    );
    for view in &cooked.stored {
        writeln!(
            output,
            "  #{} {} in the {}, expires {}",
            view.item.id, view.item.quantity, view.item.facts.location, view.expires_on
        )
        .expect("writing to a String cannot fail");
    }
    if !cooked.byproducts.is_empty() {
        output.push_str("Left over:\n");
        for StoredByproduct { view, used_in } in &cooked.byproducts {
            let item = &view.item;
            let used_in = if used_in.is_empty() {
                String::new()
            } else {
                let names: Vec<&str> = used_in.iter().map(RecipeName::as_str).collect();
                format!("; use it in {}", names.join(", "))
            };
            writeln!(
                output,
                "  #{} {} {} in the {}, expires {}{used_in}",
                item.id, item.quantity, item.product, item.facts.location, view.expires_on
            )
            .expect("writing to a String cannot fail");
        }
    }
    if !cooked.missing.is_empty() {
        output.push_str("Not taken from stock:\n");
        for missing in &cooked.missing {
            let reason = match missing.reason {
                MissingReason::NotInStock => "not in stock",
                MissingReason::NoConversion => "stored in a unit with no conversion",
            };
            writeln!(
                output,
                "  {} {} ({reason})",
                missing.quantity, missing.product
            )
            .expect("writing to a String cannot fail");
        }
    }
    output
}

fn render_plan(plan: &Plan) -> String {
    let demand = plan.demand;
    let mut output = format!(
        "{} portions over {} days from {}\n",
        demand.portions, demand.days, demand.start
    );
    if plan.from_stock > 0 {
        writeln!(output, "From stock: {} portions", plan.from_stock)
            .expect("writing to a String cannot fail");
    }
    if plan.cooking.is_empty() {
        output.push_str("Nothing to cook.\n");
        return output;
    }
    let rows: Vec<[String; 6]> = plan
        .cooking
        .iter()
        .map(|planned| {
            [
                planned.recipe.to_string(),
                planned.cook_on.to_string(),
                planned.batches.to_string(),
                planned.portions.to_string(),
                planned.freeze.to_string(),
                if planned.is_done() {
                    "done".to_owned()
                } else if planned.batches_cooked > 0 {
                    format!("{} of {} cooked", planned.batches_cooked, planned.batches)
                } else {
                    String::new()
                },
            ]
        })
        .collect();
    output.push_str(&table(
        ["cook", "on", "batches", "portions", "freeze", ""],
        &rows,
    ));
    output
}
