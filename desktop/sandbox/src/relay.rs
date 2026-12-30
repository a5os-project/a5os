//! Copies bytes between two connections until both directions have ended.
use rustix::net::{Shutdown, shutdown};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::thread;

pub fn join(a: impl Into<OwnedFd>, b: impl Into<OwnedFd>) -> io::Result<()> {
    let (a, b) = (File::from(a.into()), File::from(b.into()));
    let (from, to) = (b.try_clone()?, a.try_clone()?);
    let back = thread::spawn(move || copy(from, to));
    copy(a, b);
    let _ = back.join();
    Ok(())
}

/// Passes on whatever has arrived. `io::copy` may splice between a socket and a pipe,
/// and then waits for more before it delivers a short message.
pub fn pass(from: &mut impl Read, to: &mut impl Write) -> io::Result<()> {
    let mut buffer = vec![0; 1 << 16];
    loop {
        match from.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(count) => to.write_all(&buffer[..count])?,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

fn copy(mut from: File, mut to: File) {
    if pass(&mut from, &mut to).is_err() {
        let _ = shutdown(&from, Shutdown::Both);
    }
    let _ = shutdown(&to, Shutdown::Write);
}
