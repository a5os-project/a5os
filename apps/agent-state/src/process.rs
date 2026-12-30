//! Process identity that survives the reuse of a PID.
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::{fs, io};

/// A PID with its start time, which together name one process.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Process {
    pub pid: i32,
    pub start: u64,
}

/// Parent and start time from /proc/PID/stat. The program name can contain
/// spaces and parentheses.
fn parse(stat: &str) -> Option<(i32, u64)> {
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_ascii_whitespace().collect();
    Some((fields.get(1)?.parse().ok()?, fields.get(19)?.parse().ok()?))
}

fn stat(pid: i32) -> Option<(i32, u64)> {
    parse(&fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

impl Process {
    /// A running process of this user. The user manager adopts orphans, so it
    /// is never a client. Its own parent is PID 1.
    pub fn client(pid: i32) -> Option<Self> {
        let (parent, start) = stat(pid)?;
        // SAFETY: getuid has no arguments and cannot fail.
        let own = fs::metadata(format!("/proc/{pid}")).ok()?.uid() == unsafe { libc::getuid() };
        (own && parent > 1).then_some(Self { pid, start })
    }

    pub fn is_ancestor_of(self, mut pid: i32) -> bool {
        while let Some((parent, start)) = stat(pid) {
            if self == (Self { pid, start }) {
                return true;
            }
            pid = parent;
        }
        false
    }

    /// Becomes readable when this process exits.
    pub fn open(self) -> io::Result<OwnedFd> {
        let fd = open(self.pid)?;
        match stat(self.pid) {
            Some((_, start)) if start == self.start => Ok(fd),
            _ => Err(io::Error::other("The client has exited.")),
        }
    }
}

pub fn open(pid: i32) -> io::Result<OwnedFd> {
    // SAFETY: pidfd_open takes a PID and flags, and returns a new descriptor or -1.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the successful call transfers this descriptor to us.
    Ok(unsafe { OwnedFd::from_raw_fd(fd as i32) })
}

/// Sleeps until a descriptor is readable and returns its index.
pub fn wait(descriptors: &[&dyn AsRawFd]) -> io::Result<usize> {
    let mut polls: Vec<libc::pollfd> = descriptors
        .iter()
        .map(|fd| libc::pollfd {
            fd: fd.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        })
        .collect();
    loop {
        // SAFETY: the pointer and length describe a live array of descriptors.
        let count = unsafe { libc::poll(polls.as_mut_ptr(), polls.len() as libc::nfds_t, -1) };
        if let Some(index) = polls.iter().position(|poll| count > 0 && poll.revents != 0) {
            return Ok(index);
        }
        let error = io::Error::last_os_error();
        if count < 0 && error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, id};

    #[test]
    fn reads_odd_names() {
        let tail = "S 41 7 7 0 -1 4194304 1 0 0 0 3 4 0 0 20 0 1 0 8675309 1 2";
        assert_eq!(parse(&format!("7 (a) b (c) {tail}")), Some((41, 8675309)));
        assert_eq!(parse("7 (short) S 41"), None);
    }

    #[test]
    fn follows_parents_and_exits() {
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        let pid = child.id() as i32;
        let own = Process::client(id() as i32).unwrap();
        let process = Process::client(pid).unwrap();
        assert!(own.is_ancestor_of(pid));
        assert!(process.is_ancestor_of(pid));
        assert!(!process.is_ancestor_of(own.pid));
        // The same PID with another start time is another process.
        let reused = Process {
            start: own.start + 1,
            ..own
        };
        assert!(!reused.is_ancestor_of(pid));
        assert!(reused.open().is_err());

        let exit = process.open().unwrap();
        let own = own.open().unwrap();
        child.kill().unwrap();
        assert_eq!(wait(&[&own, &exit]).unwrap(), 1);
        child.wait().unwrap();
        assert!(process.open().is_err());
        assert_eq!(Process::client(pid), None);
    }

    #[test]
    fn refuses_system_processes() {
        assert_eq!(Process::client(1), None);
        assert_eq!(Process::client(-1), None);
    }
}
