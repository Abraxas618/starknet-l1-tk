//! The block producer's tables on disk.
//!
//! - [`disk_storage`]: what a node asks of a storage on disk, and the rules that hold for each.
//! - [`redb_storage`]: [`starknet_pq_p2p::storage::Storage`] in a redb database file.
//! - `table_names`: the names of the tables.
//! - [`table_rows`]: the byte encoding of the rows.

pub mod disk_storage;
#[cfg(test)]
mod generated_state_rows;
pub mod redb_storage;
mod table_names;
pub mod table_rows;
