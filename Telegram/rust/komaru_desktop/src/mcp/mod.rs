//! Lets AI agents use the client that is already running. An agent starts the
//! same file with `--mcp`, it speaks the Model Context Protocol and passes
//! everything to the client through a pipe of the current user.

mod pipe;
mod protocol;
mod tools;

pub use pipe::{Listener, command, relay};
pub use protocol::{Call, Rules};
pub use tools::{Done, GROUPS, Step, TOOLS, Tool, answer, plan, scrub};
