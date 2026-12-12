fn tcp(port: u16, scenario: &str, ms: u64, verify: Option<usize>) -> io::Result<()> {
    let mut sock = TcpStream::connect(("127.0.0.1", port))?;
    sock.set_nodelay(true)?;
    sock.set_read_timeout(Some(Duration::from_secs(30)))?;
    sock.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut reply = vec![];
    measure(scenario, ms, verify, |b| {
        sock.write_all(&b.req)?;
        reply.resize(b.rep.len(), 0);
        sock.read_exact(&mut reply)?;
        if reply != b.rep {
            let first = reply.iter().zip(&b.rep).position(|(a, b)| a != b).unwrap();
            panic!(
                "unexpected reply at {}: {:?}",
                first,
                String::from_utf8_lossy(&reply[first..reply.len().min(first + 100)])
            );
        }
        Ok(())
    })
}
