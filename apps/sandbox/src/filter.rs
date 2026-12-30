//! Seccomp program for everything inside. Bubblewrap loads it after its own setup.
use crate::Res;
use rustix::fs::{MemfdFlags, SeekFrom, memfd_create, seek};
use std::fs::File;
use std::io::Write;
use std::os::fd::OwnedFd;

#[cfg(target_arch = "x86_64")]
const ARCH: u32 = 0xc000_003e;
#[cfg(target_arch = "aarch64")]
const ARCH: u32 = 0xc000_00b7;

/// io_uring opens sockets and files without passing this filter.
const MISSING: &[i64] = &[
    libc::SYS_io_uring_setup,
    libc::SYS_io_uring_enter,
    libc::SYS_io_uring_register,
];
/// Kernel keys are not namespaced. A socket peer's pidfd refers to a host process.
const REFUSED: &[i64] = &[
    libc::SYS_keyctl,
    libc::SYS_add_key,
    libc::SYS_request_key,
    libc::SYS_bpf,
    libc::SYS_perf_event_open,
    libc::SYS_userfaultfd,
    libc::SYS_pidfd_getfd,
];
const FAMILIES: &[i32] = &[
    libc::AF_UNIX,
    libc::AF_INET,
    libc::AF_INET6,
    libc::AF_NETLINK,
];

const LOAD: u16 = 0x20;
const EQUAL: u16 = 0x15;
const AT_LEAST: u16 = 0x35;
const RETURN: u16 = 0x06;
const ALLOW: u32 = 0x7fff_0000;
const KILL: u32 = 0x8000_0000;
const ERRNO: u32 = 0x0005_0000;

/// Keeps a crash from reaching the host's crash handler. That one runs outside, reads the
/// memory of the crashed program, stores it, and shows a window for the person's apps.
///
/// The limit is 1 and **not 0**. Zero only stops files. A handler behind a pipe, such as
/// systemd-coredump, starts for every limit except exactly 1, which the kernel reserves for
/// this in fs/coredump.c. tests/sandbox/crash.py shows both on Debian.
pub fn no_crash_handler() -> std::io::Result<()> {
    let limit = libc::rlimit {
        rlim_cur: 1,
        rlim_max: 1,
    };
    // SAFETY: one system call that reads a live value.
    match unsafe { libc::setrlimit(libc::RLIMIT_CORE, &limit) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}

/// Refuses to handle a workspace without that. An administrator can set the highest value to
/// 0, and nobody can go back to 1 from there.
pub fn no_crash_handler_or_stop() -> Res<()> {
    no_crash_handler().map_err(|_| {
        "This account may not use core limit 1, which keeps crashes inside the sandbox. Raise its hard limit for core files, for example in /etc/security/limits.conf."
            .into()
    })
}

/// The limit that keeps the kernel from starting a crash handler, see [`no_crash_handler`],
/// must stay exactly 1. Lowering it to 0 would undo that. Programs such as gpg do so for
/// their own safety and stop on an error, so they hear that it worked.
fn keep_core_limit(code: &mut Vec<(u16, u8, u8, u32)>) {
    code.extend([
        (EQUAL, 0, 4, libc::SYS_setrlimit as u32),
        (LOAD, 0, 0, 16),
        (EQUAL, 0, 1, libc::RLIMIT_CORE),
        (RETURN, 0, 0, ERRNO),
        (RETURN, 0, 0, ALLOW),
        // This one also reads limits, without a new value.
        (EQUAL, 0, 8, libc::SYS_prlimit64 as u32),
        (LOAD, 0, 0, 24),
        (EQUAL, 0, 5, libc::RLIMIT_CORE),
        (LOAD, 0, 0, 32),
        (EQUAL, 0, 2, 0),
        (LOAD, 0, 0, 36),
        (EQUAL, 1, 0, 0),
        (RETURN, 0, 0, ERRNO),
        (RETURN, 0, 0, ALLOW),
    ]);
}

fn program() -> Vec<(u16, u8, u8, u32)> {
    let mut code = vec![
        (LOAD, 0, 0, 4),
        // 32-bit programs use other numbers, which this filter does not know.
        (EQUAL, 1, 0, ARCH),
        (RETURN, 0, 0, KILL),
        (LOAD, 0, 0, 0),
        // The x32 calls repeat the ordinary ones under higher numbers.
        (AT_LEAST, 0, 1, 0x4000_0000),
        (RETURN, 0, 0, ERRNO | libc::ENOSYS as u32),
    ];
    for (calls, error) in [(MISSING, libc::ENOSYS), (REFUSED, libc::EPERM)] {
        for call in calls {
            code.push((EQUAL, 0, 1, *call as u32));
            code.push((RETURN, 0, 0, ERRNO | error as u32));
        }
    }
    keep_core_limit(&mut code);
    code.push((EQUAL, 2, 0, libc::SYS_socket as u32));
    code.push((EQUAL, 1, 0, libc::SYS_socketpair as u32));
    code.push((RETURN, 0, 0, ALLOW));
    code.push((LOAD, 0, 0, 16));
    for family in FAMILIES {
        code.push((EQUAL, 0, 1, *family as u32));
        code.push((RETURN, 0, 0, ALLOW));
    }
    code.push((RETURN, 0, 0, ERRNO | libc::EAFNOSUPPORT as u32));
    code
}

pub fn file() -> Res<OwnedFd> {
    let mut file = File::from(memfd_create("filter", MemfdFlags::CLOEXEC)?);
    for (code, yes, no, value) in program() {
        file.write_all(&code.to_ne_bytes())?;
        file.write_all(&[yes, no])?;
        file.write_all(&value.to_ne_bytes())?;
    }
    seek(&file, SeekFrom::Start(0))?;
    Ok(file.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Interprets the program, so a wrong jump is caught without loading it.
    fn run(arch: u32, call: i64, first: i32) -> u32 {
        run_with(arch, call, [first as u32 as u64, 0, 0])
    }

    fn run_with(arch: u32, call: i64, args: [u64; 3]) -> u32 {
        let mut data = vec![call as u32, arch, 0, 0];
        data.extend(args.iter().flat_map(|a| [*a as u32, (*a >> 32) as u32]));
        let code = program();
        let (mut at, mut value) = (0, 0);
        loop {
            let (op, yes, no, k) = code[at];
            at += 1;
            match op {
                LOAD => value = data[k as usize / 4],
                EQUAL => at += usize::from(if value == k { yes } else { no }),
                AT_LEAST => at += usize::from(if value >= k { yes } else { no }),
                _ => return k,
            }
        }
    }

    #[test]
    fn the_core_limit_can_be_read_but_not_changed() {
        let (set, both) = (libc::SYS_setrlimit, libc::SYS_prlimit64);
        let core = u64::from(libc::RLIMIT_CORE);
        // The kernel looks at the lower half of the number only.
        for core in [core, core | 1 << 32] {
            assert_eq!(run_with(ARCH, set, [core, 0x7fff_0000_1000, 0]), ERRNO);
            for pointer in [0x7fff_0000_1000, 0x1000, 0x1_0000_0000] {
                assert_eq!(run_with(ARCH, both, [0, core, pointer]), ERRNO);
                assert_eq!(run_with(ARCH, both, [77, core, pointer]), ERRNO);
            }
            assert_eq!(run_with(ARCH, both, [0, core, 0]), ALLOW);
        }
        let files = u64::from(libc::RLIMIT_NOFILE);
        assert_eq!(run_with(ARCH, set, [files, 0x1000, 0]), ALLOW);
        assert_eq!(run_with(ARCH, both, [0, files, 0x1000]), ALLOW);
        assert_eq!(
            run_with(ARCH, libc::SYS_getrlimit, [core, 0x1000, 0]),
            ALLOW
        );
    }

    #[test]
    fn only_listed_calls_and_families_are_refused() {
        let deny = |e: i32| ERRNO | e as u32;
        assert_eq!(run(ARCH, libc::SYS_read, 0), ALLOW);
        assert_eq!(run(0x4000_0003, libc::SYS_read, 0), KILL);
        assert_eq!(
            run(ARCH, libc::SYS_read | 0x4000_0000, 0),
            deny(libc::ENOSYS)
        );
        for call in MISSING {
            assert_eq!(run(ARCH, *call, 0), deny(libc::ENOSYS));
        }
        for call in REFUSED {
            assert_eq!(run(ARCH, *call, 0), deny(libc::EPERM));
        }
        for call in [libc::SYS_socket, libc::SYS_socketpair] {
            for family in 0..50 {
                let expected = if FAMILIES.contains(&family) {
                    ALLOW
                } else {
                    deny(libc::EAFNOSUPPORT)
                };
                assert_eq!(run(ARCH, call, family), expected, "{family}");
            }
        }
    }
}
