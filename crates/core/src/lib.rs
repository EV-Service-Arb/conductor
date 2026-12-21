//! The conductor without I/O: no database, network, clock or randomness. Time comes in as an
//! argument. What it says to the services is `sa_wire`; this is how it does its own part.
//!
//! - [`gbp`]: a GBP's states and moves, its gmail's role, its phone;
//! - [`alerts`]: when a destination is told of a note, and which notes are for it;
//! - [`geo`]: points and rectangles, as Google draws them;
//! - [`signature`]: how a source signs a batch, and how the conductor checks it;
//! - [`queries_cache`]: the queries cache's keys, claims and versions;
//! - [`mail`]: Google's mail about Business Profiles: its kinds, its cases, whose turn one is;
//! - [`notify`]: the Telegram rules, the conductor's own messages, the buttons' signed data, and
//!   how a delivery is retried;
//! - [`prices`]: what an item costs us and is charged;
//! - [`meters`]: a vendor's own count of what it bills, and its free units;
//! - [`tokens`]: how house credits renew and a charge falls on its payers;
//! - [`usage`]: whose bill a use lands on.

pub mod alerts;
pub mod gbp;
pub mod geo;
pub mod google;
pub mod mail;
pub mod meters;
pub mod notify;
pub mod prices;
pub mod queries_cache;
pub mod signature;
pub mod tokens;
pub mod usage;
