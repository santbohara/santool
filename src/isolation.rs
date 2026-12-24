//! Removes this process's ability to reach a network, permanently.
//!
//! A seccomp filter makes the kernel refuse every kind of socket except local
//! (AF_UNIX) ones, which Wayland and the desktop session need. The filter
//! can't be lifted again, and it also covers all threads and child processes.
use seccompiler::*;

pub fn lock() -> std::result::Result<(), String> {
    let e = |e: &dyn std::fmt::Display| format!("Couldn't block network access: {e}");
    let not_local = SeccompCondition::new(
        0,
        SeccompCmpArgLen::Dword,
        SeccompCmpOp::Ne,
        libc::AF_UNIX as u64,
    )
    .map_err(|x| e(&x))?;
    let rules = [
        (
            libc::SYS_socket,
            vec![SeccompRule::new(vec![not_local]).map_err(|x| e(&x))?],
        ),
        // Other ways to obtain a socket: io_uring, or taking one from another process.
        (libc::SYS_io_uring_setup, vec![]),
        (libc::SYS_pidfd_getfd, vec![]),
        (libc::SYS_ptrace, vec![]),
    ];
    let filter = SeccompFilter::new(
        rules.into_iter().collect(),
        SeccompAction::Allow,
        SeccompAction::Errno(libc::EACCES as u32),
        std::env::consts::ARCH
            .try_into()
            .map_err(|x: BackendError| e(&x))?,
    )
    .map_err(|x| e(&x))?;
    let prog: BpfProgram = filter.try_into().map_err(|x: BackendError| e(&x))?;
    apply_filter_all_threads(&prog).map_err(|x| e(&x))?;

    // A limit of 1 tells the kernel not to write a crash dump at all, so that
    // data in memory can't end up on disk.
    let lim = libc::rlimit {
        rlim_cur: 1,
        rlim_max: 1,
    };
    // SAFETY: setrlimit only reads the struct passed to it.
    unsafe { libc::setrlimit(libc::RLIMIT_CORE, &lim) };

    if can_reach_network() {
        return Err("Couldn't block network access: the check afterwards failed".into());
    }
    Ok(())
}

/// Tries to create internet sockets. No data is sent.
pub fn can_reach_network() -> bool {
    [
        libc::AF_INET,
        libc::AF_INET6,
        libc::AF_NETLINK,
        libc::AF_PACKET,
    ]
    .iter()
    .any(|&f| {
        // SAFETY: plain system calls; the descriptor is closed straight away.
        unsafe {
            let s = libc::socket(f, libc::SOCK_DGRAM, 0);
            if s >= 0 {
                libc::close(s);
            }
            s >= 0
        }
    })
}
