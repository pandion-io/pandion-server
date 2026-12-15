//! Composition root library for `pandion-server`.
//!
//! Wires configuration, auth/metadata, ingest, pipeline, storage, and query
//! stages with a single fixed thread pool layout and global byte budget.
//! See `docs/DESIGN.md`, `docs/RUNTIME.md`, `docs/MEMORY.md`.

#![forbid(unsafe_code)]

pub mod config;

pub use config::{Command, LogFilter, Settings, SettingsError, help_text, parse_args};
