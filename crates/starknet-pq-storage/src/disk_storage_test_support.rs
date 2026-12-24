//! What the tests of the storages on disk share: running one test on every engine, and reaching
//! the rows behind a storage's back.

use tempfile::TempDir;

use super::DiskStorage;
use crate::table_names::TABLES;

/// The rows of one table, as key and value bytes, in the order of the keys. Numbers are
/// big-endian, so that the rows of two engines compare.
pub(crate) type TableRows = Vec<(Vec<u8>, Vec<u8>)>;

/// A storage whose tables a test can reach directly.
pub(crate) trait TestStorage: DiskStorage {
    /// The rows of the table called `table`, as the database holds them.
    fn table_rows(&self, table: &str) -> TableRows;

    /// Deletes the row of `key` from the table called `table`, to break an invariant.
    fn remove_row(&mut self, table: &str, key: &[u8]);
}

/// The rows of every table.
pub(crate) fn every_row(storage: &impl TestStorage) -> [(&'static str, TableRows); TABLES.len()] {
    TABLES.map(|table| (table, storage.table_rows(table)))
}

/// The storage in `directory`, created if it is not there.
pub(crate) fn open<S: TestStorage>(directory: &TempDir) -> S {
    S::open(directory.path().join(S::ENGINE.database_name())).unwrap()
}

/// Runs each named test, a function generic over its [`TestStorage`], once per engine: as
/// `on_redb::<test>` and as `on_rocksdb::<test>`.
macro_rules! on_every_engine {
    ($($(#[$attribute:meta])* $test:ident,)*) => {
        mod on_redb {
            $(
                #[test]
                $(#[$attribute])*
                fn $test() {
                    super::$test::<crate::redb_storage::RedbStorage>();
                }
            )*
        }
        mod on_rocksdb {
            $(
                #[test]
                $(#[$attribute])*
                fn $test() {
                    super::$test::<crate::rocks_storage::RocksStorage>();
                }
            )*
        }
    };
}
pub(crate) use on_every_engine;
