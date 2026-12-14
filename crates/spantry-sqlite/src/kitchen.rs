//! The cooking-session and plan tables.

use chrono::NaiveDate;
use rusqlite::{OptionalExtension, params};
use spantry_domain::inventory::StoreError;
use spantry_domain::kitchen::{Demand, Plan, PlanStore, PlannedCooking, Session};
use spantry_domain::recipe::RecipeName;

use crate::{SqliteStore, boxed, corrupt, name};

fn day(column: &'static str, text: &str) -> Result<NaiveDate, StoreError> {
    text.parse().map_err(|_| corrupt(column, &text))
}

fn count(column: &'static str, value: i64) -> Result<u32, StoreError> {
    u32::try_from(value).map_err(|_| corrupt(column, &value))
}

impl PlanStore for SqliteStore {
    fn record_session(&self, session: &Session) -> Result<(), StoreError> {
        self.connection
            .execute(
                "INSERT INTO sessions (recipe, cooked_on, batches, portions) VALUES (?1, ?2, ?3, ?4)",
                params![
                    session.recipe.as_str(),
                    session.cooked_on.to_string(),
                    session.batches,
                    session.portions
                ],
            )
            .map_err(boxed)?;
        Ok(())
    }

    fn last_cooked(&self, recipe: &RecipeName) -> Result<Option<NaiveDate>, StoreError> {
        let last: Option<String> = self
            .connection
            .query_row(
                "SELECT max(cooked_on) FROM sessions WHERE recipe = ?1",
                params![recipe.as_str()],
                |row| row.get(0),
            )
            .map_err(boxed)?;
        last.map(|text| day("cooked_on", &text)).transpose()
    }

    fn save_plan(&self, plan: &Plan) -> Result<(), StoreError> {
        self.in_savepoint(|| {
        self.connection
            .execute_batch("DELETE FROM planned_cooking; DELETE FROM plan;")
            .map_err(boxed)?;
        self.connection
            .execute(
                "INSERT INTO plan (id, start, days, portions, from_stock) VALUES (1, ?1, ?2, ?3, ?4)",
                params![
                    plan.demand.start.to_string(),
                    plan.demand.days,
                    plan.demand.portions,
                    plan.from_stock
                ],
            )
            .map_err(boxed)?;
        for (position, planned) in (0i64..).zip(&plan.cooking) {
            self.connection
                .execute(
                    "INSERT INTO planned_cooking \
                     (position, recipe, cook_on, batches, portions, freeze, batches_cooked) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        position,
                        planned.recipe.as_str(),
                        planned.cook_on.to_string(),
                        planned.batches,
                        planned.portions,
                        planned.freeze,
                        planned.batches_cooked
                    ],
                )
                .map_err(boxed)?;
        }
            Ok(())
        })
    }

    fn plan(&self) -> Result<Option<Plan>, StoreError> {
        let header: Option<(String, i64, i64, i64)> = self
            .connection
            .query_row(
                "SELECT start, days, portions, from_stock FROM plan WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(boxed)?;
        let Some((start, days, portions, from_stock)) = header else {
            return Ok(None);
        };
        let mut statement = self
            .connection
            .prepare(
                "SELECT recipe, cook_on, batches, portions, freeze, batches_cooked \
                 FROM planned_cooking ORDER BY position",
            )
            .map_err(boxed)?;
        let cooking = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            })
            .map_err(boxed)?
            .map(|row| {
                let (recipe, cook_on, batches, portions, freeze, batches_cooked) =
                    row.map_err(boxed)?;
                Ok(PlannedCooking {
                    recipe: name("recipe", &recipe, RecipeName::new)?,
                    cook_on: day("cook_on", &cook_on)?,
                    batches: count("batches", batches)?,
                    portions: count("portions", portions)?,
                    freeze: count("freeze", freeze)?,
                    batches_cooked: count("batches_cooked", batches_cooked)?,
                })
            })
            .collect::<Result<Vec<_>, StoreError>>()?;
        Ok(Some(Plan {
            demand: Demand {
                start: day("start", &start)?,
                days: count("days", days)?,
                portions: count("portions", portions)?,
            },
            from_stock: count("from_stock", from_stock)?,
            cooking,
        }))
    }
}
