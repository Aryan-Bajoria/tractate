//! The Tractate server as a library, so integration tests can run it in-process.

pub mod api;
pub mod auth;
pub mod config;
pub mod crypto;
pub mod db;
pub mod email;
pub mod error;
pub mod export;
pub mod legal;
pub mod models;
pub mod retention;
pub mod state;
pub mod store;
pub mod swarm;
