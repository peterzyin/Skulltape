//! What other programs on this PC may do with Skulltape: one table of operations, served on a named pipe,
//! and shown to people by `skulltape-cli` and to AI agents by `skulltape-cli mcp`.
//! See docs/AGENTS-INTERFACE.md. To add an operation, add an entry to `ops::OPS`.
mod args;
mod base64;
mod client;
#[cfg(feature = "fake")]
pub mod fake;
mod host;
pub mod ops;
mod pipe;
mod protocol;
mod server;
mod time;

pub use args::{Arg, Args, Kind};
pub use base64::{decode as from_base64, encode as to_base64};
pub use client::{ask, Trouble};
pub use host::Host;
pub use ops::{Answer, Call, Effect, Op};
pub use pipe::{home, open as connect, pipe_name};
pub use protocol::{Code, Done, Failure, Image, Reply, Request};
pub use server::{answer, serve};
