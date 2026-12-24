//! Runs the real program, because the block can't be undone within a test.
use std::process::Command;

#[test]
fn network_is_refused_by_the_kernel() {
    assert!(
        santool::isolation::can_reach_network(),
        "the test itself needs a normal environment"
    );
    std::thread::spawn(|| {}).join().unwrap();
    santool::isolation::lock().unwrap();
    assert!(!santool::isolation::can_reach_network());
    let e = std::net::TcpStream::connect("127.0.0.1:9").unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied);
    assert!(std::net::UdpSocket::bind("[::1]:0").is_err());
    // Other threads and child programs are covered too; local sockets still work.
    assert!(
        !std::thread::spawn(santool::isolation::can_reach_network)
            .join()
            .unwrap()
    );
    let c = Command::new("bash")
        .args(["-c", "exec 3<>/dev/tcp/127.0.0.1/9"])
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&c.stderr).contains("Permission denied"),
        "{c:?}"
    );
    std::os::unix::net::UnixDatagram::unbound().unwrap();
}
