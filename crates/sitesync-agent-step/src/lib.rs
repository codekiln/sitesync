#![forbid(unsafe_code)]
//! The parts every sitesync adapter that works through the agent step
//! shares.
//!
//! Such an adapter never talks to its host. It answers a request with the
//! tool calls it needs (`{"ok":true,"needs":[…]}`); an agent makes them and
//! saves their raw output, and `sitesync resume` sends the request again with
//! the results in `rounds`. See `docs/adapters.md`, "The agent step".
//!
//! - [`request`]: reading one request line strictly, and the answer lines.
//! - [`session`]: walking a request's rounds, and checking that each round
//!   holds exactly the calls the adapter asks for at that point.
//! - [`extract`]: finding the JSON object a saved result starts with, and
//!   reading it with the core's strict reader.

pub mod extract;
pub mod request;
pub mod session;
