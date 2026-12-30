//! RESP command sessions over the native store, in process or over TCP.

mod acknowledgement;
mod acl;
mod admission;
mod blocking_list;
mod blocking_stream;
mod client;
#[cfg(feature = "cluster")]
mod cluster;
mod command_clock;
mod commands;
mod config;
mod connection;
mod database;
mod debug;
#[cfg(feature = "lua")]
mod deferred;
mod diagnostics;
mod embedded;
mod engine;
mod hash_slot;
mod himport;
mod identity;
mod indexing;
mod keyspace;
mod limits;
mod lolwut;
mod memory;
mod memory_controls;
mod modes;
mod native_io;
mod persistence;
mod pipeline;
mod pubsub;
#[cfg(any(
    feature = "lua",
    feature = "timeseries",
    all(feature = "search", feature = "cluster")
))]
mod query_queue;
mod rdb;
mod reactor;
mod replay;
#[cfg(feature = "replication")]
mod replication;
mod resp;
pub mod resp_codec;
mod runtime;
#[cfg(feature = "lua")]
mod scripting;
#[cfg(test)]
#[path = "../tests/support/directory.rs"]
mod test_directory;
#[cfg(test)]
#[path = "../tests/support/engine.rs"]
mod test_engine;
pub use embedded::{EmbeddedCommands, EmbeddedConnection};

#[cfg(feature = "search")]
mod search;
#[cfg(not(feature = "search"))]
#[path = "search_absent.rs"]
mod search;
#[cfg(feature = "search")]
mod search_cluster;
#[cfg(feature = "sentinel")]
mod sentinel;
mod session;
mod shutdown;
mod startup;
#[cfg(feature = "timeseries")]
mod timeseries_cluster;
#[cfg(feature = "tls")]
mod tls;
#[cfg(any(feature = "timeseries", all(feature = "search", feature = "cluster")))]
mod topology;
#[cfg(not(feature = "tls"))]
use std::net::TcpStream as Transport;
#[cfg(feature = "tls")]
use tls::Stream as Transport;
mod transaction;
mod transfer;

pub use startup::run;

#[cfg(test)]
use connection::turn_admission_tests;
use connection::{Connection, RECEIVE, REPLY_BATCH, RETAIN_BUFFER, TurnState, discard_pages};
use engine::{Engine, EngineSource, Memory};
use reactor::MAINTENANCE;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};
