//! Which programs may call Spantry over the network. Each has a key of its
//! own, so one can be shut out without touching the others.

use std::fmt::{self, Write};

use chrono::NaiveDate;
use sha2::{Digest, Sha256};

use crate::inventory::{Clock, EmptyName, StoreError, normalise};

/// What a client's key opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Everything the owner can do.
    Full,
    /// Only what an agent is trusted with: reading, and making a plan.
    Agent,
}

impl Access {
    /// The stable name used in storage and on the command line.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Access::Full => "full",
            Access::Agent => "agent",
        }
    }

    /// The access with this name, if there is one.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        [Access::Full, Access::Agent]
            .into_iter()
            .find(|access| access.name() == name)
    }

    /// Whether this access covers what needs `needed`.
    #[must_use]
    pub fn covers(self, needed: Access) -> bool {
        self == Access::Full || self == needed
    }
}

/// A client's name, trimmed and lower-cased.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientName(String);

impl ClientName {
    /// # Errors
    /// [`EmptyName`] when `text` is blank.
    pub fn new(text: &str) -> Result<Self, EmptyName> {
        normalise(text).map(ClientName)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ClientName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A program that may call Spantry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    pub name: ClientName,
    pub access: Access,
    pub added_on: NaiveDate,
}

/// A client's secret. It is shown once, when the client is added; only its
/// [`Fingerprint`] is stored.
pub struct Key(String);

impl Key {
    fn from_entropy(entropy: [u8; 32]) -> Self {
        Key(format!("spantry_{}", hex(&entropy)))
    }

    /// The key as the client presents it.
    #[must_use]
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

/// The SHA-256 of a key, as hexadecimal digits. Keys are 256 random bits, so
/// a plain hash cannot be searched back to one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fingerprint(String);

impl Fingerprint {
    fn of(key: &str) -> Self {
        Fingerprint(hex(&Sha256::digest(key.as_bytes())))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        write!(text, "{byte:02x}").expect("writing to a String cannot fail");
        text
    })
}

/// Where the clients are kept.
pub trait ClientStore {
    /// Stores a client, and says whether its name was free.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    fn insert_client(&self, client: &Client, key: &Fingerprint) -> Result<bool, StoreError>;

    /// Every client, ordered by name.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn clients(&self) -> Result<Vec<Client>, StoreError>;

    /// The client whose key has this fingerprint.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be read.
    fn client_with(&self, key: &Fingerprint) -> Result<Option<Client>, StoreError>;

    /// Removes a client and says whether there was one to remove.
    ///
    /// # Errors
    /// [`StoreError`] when the store cannot be written.
    fn remove_client(&self, name: &ClientName) -> Result<bool, StoreError>;
}

impl<T: ClientStore + ?Sized> ClientStore for &T {
    fn insert_client(&self, client: &Client, key: &Fingerprint) -> Result<bool, StoreError> {
        (**self).insert_client(client, key)
    }
    fn clients(&self) -> Result<Vec<Client>, StoreError> {
        (**self).clients()
    }
    fn client_with(&self, key: &Fingerprint) -> Result<Option<Client>, StoreError> {
        (**self).client_with(key)
    }
    fn remove_client(&self, name: &ClientName) -> Result<bool, StoreError> {
        (**self).remove_client(name)
    }
}

/// Why a change to the clients was refused.
#[derive(Debug, thiserror::Error)]
pub enum AccessError {
    #[error("there is already a client called {0}; remove it first to give it a new key")]
    AlreadyExists(ClientName),
    #[error("no client called {0}")]
    NotFound(ClientName),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The operations on the clients that may call Spantry.
pub struct Clients<S> {
    store: S,
}

impl<S: ClientStore> Clients<S> {
    pub fn new(store: S) -> Self {
        Clients { store }
    }

    /// Lets a new client in and returns its key, made from `entropy`, which
    /// must come fresh from a secure random source.
    ///
    /// # Errors
    /// [`AccessError::AlreadyExists`] or a store failure.
    pub fn add(
        &self,
        name: ClientName,
        access: Access,
        clock: &impl Clock,
        entropy: [u8; 32],
    ) -> Result<Key, AccessError> {
        let key = Key::from_entropy(entropy);
        let client = Client {
            name,
            access,
            added_on: clock.today(),
        };
        if self
            .store
            .insert_client(&client, &Fingerprint::of(key.reveal()))?
        {
            Ok(key)
        } else {
            Err(AccessError::AlreadyExists(client.name))
        }
    }

    /// Every client, ordered by name.
    ///
    /// # Errors
    /// A store failure.
    pub fn list(&self) -> Result<Vec<Client>, AccessError> {
        Ok(self.store.clients()?)
    }

    /// Shuts a client out, from its next request on.
    ///
    /// # Errors
    /// [`AccessError::NotFound`] or a store failure.
    pub fn remove(&self, name: &ClientName) -> Result<(), AccessError> {
        if self.store.remove_client(name)? {
            Ok(())
        } else {
            Err(AccessError::NotFound(name.clone()))
        }
    }

    /// The client that `key` belongs to, if any.
    ///
    /// # Errors
    /// A store failure.
    pub fn with_key(&self, key: &str) -> Result<Option<Client>, AccessError> {
        Ok(self.store.client_with(&Fingerprint::of(key))?)
    }
}
