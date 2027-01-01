use chrono::NaiveDate;
use spantry_domain::access::{Access, AccessError, ClientName, Clients};
use spantry_domain::inventory::Clock;
use spantry_sqlite::SqliteStore;

struct FixedClock;

impl Clock for FixedClock {
    fn today(&self) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()
    }
}

fn name(text: &str) -> ClientName {
    ClientName::new(text).unwrap()
}

#[test]
fn a_key_belongs_to_its_client_until_the_client_is_removed() {
    let store = SqliteStore::open_in_memory().unwrap();
    let clients = Clients::new(&store);
    let speech = clients
        .add(name("Speech"), Access::Full, &FixedClock, [1; 32])
        .unwrap();
    let agent = clients
        .add(name("Agent"), Access::Agent, &FixedClock, [2; 32])
        .unwrap();

    let found = clients.with_key(agent.reveal()).unwrap().unwrap();
    clients.remove(&name("agent")).unwrap();

    assert_eq!((found.name, found.access), (name("agent"), Access::Agent));
    assert_eq!(clients.with_key(agent.reveal()).unwrap(), None);
    assert!(clients.with_key(speech.reveal()).unwrap().is_some());
}

#[test]
fn a_taken_name_keeps_its_key() {
    let store = SqliteStore::open_in_memory().unwrap();
    let clients = Clients::new(&store);
    let first = clients
        .add(name("speech"), Access::Full, &FixedClock, [1; 32])
        .unwrap();

    let again = clients.add(name("Speech"), Access::Full, &FixedClock, [2; 32]);

    assert!(matches!(again, Err(AccessError::AlreadyExists(_))));
    assert!(clients.with_key(first.reveal()).unwrap().is_some());
}
