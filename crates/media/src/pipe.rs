//! Frames from one FFmpeg through our own drawing into another. Three frames wait on either side at most, so
//! the memory stays small, and neither side can block us for good: threads of their own read and write.
use crate::run::{start, Running, Watch};
use anyhow::{bail, Result};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    sync::mpsc::{channel, Receiver, Sender},
    thread,
};

const WAITING: usize = 3;

/// Gives the frames of a video, packed, one after another.
pub struct Decoder {
    child: Running,
    frames: Receiver<Vec<u8>>,
    /// Buffers to fill. The thread ends with it.
    empty: Sender<Vec<u8>>,
}

impl Decoder {
    /// `command` writes frames of `size` bytes to its output.
    pub fn new(command: Command, size: usize) -> Result<Self> {
        let mut child = start(command, Stdio::null(), Stdio::piped())?;
        let mut from = child.stdout()?;
        let (empty, to_fill) = channel::<Vec<u8>>();
        let (filled, frames) = channel();
        thread::spawn(move || {
            for mut buffer in to_fill {
                buffer.resize(size, 0);
                if from.read_exact(&mut buffer).is_err() || filled.send(buffer).is_err() {
                    break;
                }
            }
        });
        for _ in 0..WAITING {
            let _ = empty.send(Vec::new());
        }
        Ok(Self {
            child,
            frames,
            empty,
        })
    }

    /// The next frame, or None after the last one. `spare` is a buffer that is not needed any more.
    pub fn next(&mut self, spare: Vec<u8>, watch: &mut Watch) -> Result<Option<Vec<u8>>> {
        let Some(frame) = watch.wait(&self.frames, "ffmpeg")? else {
            watch.finish(&mut self.child)?;
            return Ok(None);
        };
        let _ = self.empty.send(spare);
        Ok(Some(frame))
    }
}

/// Takes the frames of a video, one after another.
pub struct Encoder {
    child: Running,
    frames: Sender<Vec<u8>>,
    /// Buffers that have been written.
    empty: Receiver<Vec<u8>>,
}

impl Encoder {
    /// `command` reads frames from its input.
    pub fn new(command: Command) -> Result<Self> {
        let mut child = start(command, Stdio::piped(), Stdio::null())?;
        let mut to = child.stdin()?;
        let (frames, to_write) = channel::<Vec<u8>>();
        let (written, empty) = channel();
        for _ in 0..WAITING {
            let _ = written.send(Vec::new());
        }
        thread::spawn(move || {
            for frame in to_write {
                if to.write_all(&frame).is_err() || written.send(frame).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            frames,
            empty,
        })
    }

    /// A buffer for the next frame, as soon as there is room.
    pub fn buffer(&mut self, watch: &mut Watch) -> Result<Vec<u8>> {
        match watch.wait(&self.empty, "ffmpeg")? {
            Some(buffer) => Ok(buffer),
            None => {
                watch.finish(&mut self.child)?;
                bail!("ffmpeg stopped before the end")
            }
        }
    }

    pub fn push(&mut self, frame: Vec<u8>) {
        // If the thread has ended, the next `buffer` or `finish` says why.
        let _ = self.frames.send(frame);
    }

    /// Waits until the file is complete.
    pub fn finish(mut self, watch: &mut Watch) -> Result<()> {
        drop(self.frames);
        while watch.wait(&self.empty, "ffmpeg")?.is_some() {}
        watch.finish(&mut self.child)
    }
}

/// All that a program writes to its output.
pub fn output(command: Command, watch: &mut Watch) -> Result<Vec<u8>> {
    let mut child = start(command, Stdio::null(), Stdio::piped())?;
    let mut from = child.stdout()?;
    let (send, parts) = channel();
    thread::spawn(move || {
        let mut buffer = vec![0; 1 << 16];
        while let Ok(read @ 1..) = from.read(&mut buffer) {
            if send.send(buffer[..read].to_vec()).is_err() {
                break;
            }
        }
    });
    let mut all = Vec::new();
    while let Some(part) = watch.wait(&parts, "ffmpeg")? {
        all.extend(part);
    }
    watch.finish(&mut child)?;
    Ok(all)
}
