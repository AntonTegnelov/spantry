//! Commands for the programs that may call the API.

use clap::Subcommand;
use spantry_domain::access::{Access, ClientName, ClientStore, Clients};
use spantry_domain::inventory::Clock;

use crate::Failure;
use crate::render::table;

#[derive(Subcommand)]
pub enum ClientCommand {
    /// Let a program call the API. Prints its key and nothing else; the key
    /// is not stored and cannot be shown again.
    Add {
        name: String,
        /// Open only `/mcp`, where an agent can read and make a plan.
        #[arg(long)]
        agent: bool,
    },
    /// List the programs that may call the API.
    List,
    /// Shut a program out, from its next request on.
    Remove { name: String },
}

pub fn execute<S: ClientStore>(
    clients: &Clients<S>,
    clock: &impl Clock,
    command: ClientCommand,
) -> Result<String, Failure> {
    Ok(match command {
        ClientCommand::Add { name, agent } => {
            let access = if agent { Access::Agent } else { Access::Full };
            let mut entropy = [0; 32];
            getrandom::fill(&mut entropy)?;
            let key = clients.add(ClientName::new(&name)?, access, clock, entropy)?;
            format!("{}\n", key.reveal())
        }
        ClientCommand::List => {
            let clients = clients.list()?;
            if clients.is_empty() {
                return Ok("No client can call the API yet.\n".to_owned());
            }
            let rows: Vec<[String; 3]> = clients
                .iter()
                .map(|client| {
                    [
                        client.name.to_string(),
                        client.access.name().to_owned(),
                        client.added_on.to_string(),
                    ]
                })
                .collect();
            table(["client", "access", "added"], &rows)
        }
        ClientCommand::Remove { name } => {
            let name = ClientName::new(&name)?;
            clients.remove(&name)?;
            format!("{name} can no longer call the API\n")
        }
    })
}
