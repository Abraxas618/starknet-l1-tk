//! What the tests of the storages on disk share: running one test on every engine, and reaching
//! the rows behind a storage's back.

use tempfile::TempDir;

use super::DiskStorage;

/// The rows of one table, as key and value bytes, in the order of the keys. Numbers are
/// big-endian.
pub(crate) type TableRows = Vec<(Vec<u8>, Vec<u8>)>;

/// A storage whose tables a test can reach directly.
pub(crate) trait TestStorage: DiskStorage {
    /// The rows of the table called `table`, as the database holds them.
    fn table_rows(&self, table: &str) -> TableRows;

    /// Deletes the row of `key` from the table called `table`, to break an invariant.
    fn remove_row(&mut self, table: &str, key: &[u8]);
}

/// The storage in `directory`, created if it is not there.
pub(crate) fn open<S: TestStorage>(directory: &TempDir) -> S {
    S::open(directory.path().join("chain.redb")).unwrap()
}

/// Runs each named test, a function generic over its [`TestStorage`], on every engine: as
/// `on_redb::<test>`.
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
    };
}
pub(crate) use on_every_engine;
