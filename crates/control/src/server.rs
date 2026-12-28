//! The app's side: accepts clients, checks what they ask and runs it.
use crate::{
    args::Args,
    ops::{self, Call},
    pipe,
    protocol::*,
    Host,
};
use anyhow::Result;
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read, Write},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

/// No request is longer.
const LONGEST: u64 = 64 * 1024;
const MOST_CLIENTS: usize = 16;

/// Serves the pipe on threads of its own until the program ends. It also listens while agent control is off,
/// but then only to say so.
pub fn serve(name: &str, host: Arc<dyn Host>) -> Result<()> {
    let first = pipe::create(name, true)?;
    let name = name.to_owned();
    let clients = Arc::new(AtomicUsize::new(0));
    thread::spawn(move || {
        let mut end = first;
        loop {
            let came = pipe::wait_for_client(&end);
            // Before this client is served, so that the next one always finds an end.
            let next = loop {
                match pipe::create(&name, false) {
                    Ok(next) => break next,
                    Err(e) => {
                        tracing::error!("control: {e:#}");
                        thread::sleep(Duration::from_secs(1));
                    }
                }
            };
            let client = std::mem::replace(&mut end, next);
            if came.is_err() || clients.load(Ordering::Relaxed) >= MOST_CLIENTS {
                continue;
            }
            clients.fetch_add(1, Ordering::Relaxed);
            let (host, left) = (host.clone(), Leaving(clients.clone()));
            thread::spawn(move || {
                let _left = left;
                // An error here means that the client is gone.
                let _ = talk(&client, &*host);
            });
        }
    });
    Ok(())
}

/// Counts a client out, even after a panic.
struct Leaving(Arc<AtomicUsize>);

impl Drop for Leaving {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn talk(client: &File, host: &dyn Host) -> io::Result<()> {
    let mut reader = BufReader::new(client);
    loop {
        let mut line = vec![];
        if reader.by_ref().take(LONGEST).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        if !line.ends_with(b"\n") {
            let error = Failure::new(Code::BadRequest, "A request is one line of at most 64 KB.");
            return send(client, &Reply::Error(error));
        }
        let cancel = AtomicBool::new(false);
        let mut last = 0.0;
        let mut progress = |done: f32| {
            if done - last >= 0.01 {
                last = done;
                // A client that left does not want the rest.
                if send(client, &Reply::Progress(done.min(1.0))).is_err() {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
        };
        let reply = match serde_json::from_slice(&line) {
            Ok(request) => answer(host, request, &mut progress, &cancel),
            Err(e) => Reply::Error(Failure::new(
                Code::BadRequest,
                format!("This is not a request: {e}."),
            )),
        };
        send(client, &reply)?;
    }
}

fn send(mut client: &File, reply: &Reply) -> io::Result<()> {
    let mut line = serde_json::to_vec(reply)?;
    line.push(b'\n');
    client.write_all(&line)
}

/// Never trusts the client: everything is checked here.
pub fn answer(
    host: &dyn Host,
    request: Request,
    progress: &mut dyn FnMut(f32),
    cancel: &AtomicBool,
) -> Reply {
    if !host.settings().agent_control {
        return Reply::Error(Failure::new(
            Code::Off,
            "Skulltape does not let other programs control it yet. The user can switch that on in Skulltape, in \
             Settings > App. Ask the user to do it, then try again.",
        ));
    }
    let Some(op) = ops::find(&request.op) else {
        let known: Vec<_> = ops::OPS.iter().map(|op| op.name).collect();
        let message = format!(
            "There is no such operation. Possible: {}.",
            known.join(", ")
        );
        return Reply::Error(Failure::new(Code::BadRequest, message));
    };
    let args = match Args::check(op.args, request.args) {
        Ok(args) => args,
        Err(message) => return Reply::Error(Failure::new(Code::BadRequest, message)),
    };
    // The log of the app says what others did with it.
    match (op.run)(&mut Call {
        host,
        args,
        progress,
        cancel,
    }) {
        Ok(answer) => {
            tracing::info!("control: {} done", op.name);
            Reply::Ok(Done {
                data: answer.data,
                image: answer.image,
            })
        }
        Err(e) => {
            tracing::info!("control: {} refused: {e:#}", op.name);
            Reply::Error(Failure::new(Code::Refused, sentence(&format!("{e:#}"))))
        }
    }
}

/// The app's own errors start small and have no full stop.
fn sentence(text: &str) -> String {
    let first = text.split(' ').next().unwrap_or_default();
    let mut out = text.to_owned();
    // Not names, such as `first_kill` or a file.
    if first.bytes().all(|b| b.is_ascii_lowercase()) {
        out[..first.len().min(1)].make_ascii_uppercase();
    }
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences() {
        assert_eq!(
            sentence("this clip no longer exists"),
            "This clip no longer exists."
        );
        assert_eq!(
            sentence("first_kill comes later."),
            "first_kill comes later."
        );
        assert_eq!(sentence("Skulltape is busy"), "Skulltape is busy.");
        assert_eq!(sentence(""), ".");
    }
}
