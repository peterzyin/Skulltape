//! The other side: one connection, one request at a time.
use crate::protocol::{Done, Failure, Reply, Request};
use std::{
    fs::File,
    io::{BufRead, BufReader, Write},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// The app said no.
    App(Failure),
    /// The connection broke, for example because the app was closed.
    Lost,
    /// `progress` said stop.
    Stopped,
}

/// `progress` gets 0.0 to 1.0 and answers whether to go on. Stopping drops the connection, which is how the
/// app learns that nobody waits any more.
pub fn ask(
    pipe: File,
    request: &Request,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<Done, Trouble> {
    let mut line = serde_json::to_vec(request).map_err(|_| Trouble::Lost)?;
    line.push(b'\n');
    (&pipe).write_all(&line).map_err(|_| Trouble::Lost)?;
    for line in BufReader::new(pipe).split(b'\n') {
        let line = line.map_err(|_| Trouble::Lost)?;
        match serde_json::from_slice(&line).map_err(|_| Trouble::Lost)? {
            Reply::Progress(done) => {
                if !progress(done) {
                    return Err(Trouble::Stopped);
                }
            }
            Reply::Ok(done) => return Ok(done),
            Reply::Error(failure) => return Err(Trouble::App(failure)),
        }
    }
    Err(Trouble::Lost)
}
