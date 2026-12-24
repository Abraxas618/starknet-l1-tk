//! Which engine keeps a node's chain on disk.

use core::fmt;

/// An embedded database a node can keep its tables in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StorageEngine {
    /// One file, written by a pure-Rust library.
    Redb,
    /// A directory of files, written by a C++ library.
    #[default]
    RocksDb,
}

impl StorageEngine {
    pub const ALL: [Self; 2] = [Self::Redb, Self::RocksDb];

    /// The engine's name on a command line.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Redb => "redb",
            Self::RocksDb => "rocksdb",
        }
    }

    /// The engine called `name`, if there is one.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|engine| engine.name() == name)
    }

    /// The name of the engine's database inside a data directory. Each engine has its own, so
    /// none opens a database of another.
    pub const fn database_name(self) -> &'static str {
        match self {
            Self::Redb => "chain.redb",
            Self::RocksDb => "chain.rocksdb",
        }
    }
}

impl fmt::Display for StorageEngine {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}
