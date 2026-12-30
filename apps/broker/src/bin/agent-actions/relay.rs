//! Inside a sandbox there is no bus, only a socket. Copy bytes to the server
//! that the sandbox runs outside, where the agent cannot change its name.
use std::{
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::Path,
    thread,
};

pub fn run(path: &Path) -> io::Result<()> {
    let mut socket = UnixStream::connect(path)?;
    let mut requests = socket.try_clone()?;
    thread::spawn(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut requests);
        let _ = requests.shutdown(Shutdown::Write);
    });
    // Returning ends the process, even if the client never closes its end.
    let mut output = io::stdout().lock();
    let mut buffer = [0; 16 * 1024];
    loop {
        match socket.read(&mut buffer) {
            Ok(0) => return Ok(()),
            // The server was killed with requests still unread.
            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => return Ok(()),
            Ok(count) => {
                output.write_all(&buffer[..count])?;
                output.flush()?;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}
