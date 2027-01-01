//! The table of programs that may call the API.

use rusqlite::{OptionalExtension, Row, params};
use spantry_domain::access::{Access, Client, ClientName, ClientStore, Fingerprint};
use spantry_domain::inventory::StoreError;

use crate::{SqliteStore, boxed, corrupt, name};

/// The raw columns of one `clients` row.
type ClientRow = (String, String, String);

fn read(row: &Row<'_>) -> rusqlite::Result<ClientRow> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
}

fn client((client_name, access, added_on): &ClientRow) -> Result<Client, StoreError> {
    Ok(Client {
        name: name("name", client_name, ClientName::new)?,
        access: Access::named(access).ok_or_else(|| corrupt("access", access))?,
        added_on: added_on
            .parse()
            .map_err(|_| corrupt("added_on", added_on))?,
    })
}

impl ClientStore for SqliteStore {
    fn insert_client(&self, client: &Client, key: &Fingerprint) -> Result<bool, StoreError> {
        let inserted = self
            .connection
            .execute(
                "INSERT INTO clients (name, access, added_on, fingerprint) \
                 VALUES (?1, ?2, ?3, ?4) ON CONFLICT (name) DO NOTHING",
                params![
                    client.name.as_str(),
                    client.access.name(),
                    client.added_on.to_string(),
                    key.as_str()
                ],
            )
            .map_err(boxed)?;
        Ok(inserted == 1)
    }

    fn clients(&self) -> Result<Vec<Client>, StoreError> {
        let mut statement = self
            .connection
            .prepare("SELECT name, access, added_on FROM clients ORDER BY name")
            .map_err(boxed)?;
        let rows = statement.query_map([], read).map_err(boxed)?;
        rows.map(|row| client(&row.map_err(boxed)?)).collect()
    }

    fn client_with(&self, key: &Fingerprint) -> Result<Option<Client>, StoreError> {
        self.connection
            .query_row(
                "SELECT name, access, added_on FROM clients WHERE fingerprint = ?1",
                params![key.as_str()],
                read,
            )
            .optional()
            .map_err(boxed)?
            .map(|row| client(&row))
            .transpose()
    }

    fn remove_client(&self, name: &ClientName) -> Result<bool, StoreError> {
        let removed = self
            .connection
            .execute(
                "DELETE FROM clients WHERE name = ?1",
                params![name.as_str()],
            )
            .map_err(boxed)?;
        Ok(removed == 1)
    }
}
