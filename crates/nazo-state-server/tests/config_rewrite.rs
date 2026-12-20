use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

struct Server(Child, TcpStream);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Server {
    fn start(path: Option<&Path>, extra: &[&str]) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_nazo-state-server"));
        cmd.arg("127.0.0.1:0");
        if let Some(path) = path {
            cmd.arg("--config").arg(path);
        }
        let mut child = cmd.args(extra).stdout(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let stream = TcpStream::connect(line.trim()).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        Self(child, stream)
    }
    fn check(&mut self, command: &[u8], expected: &[u8]) {
        self.1.write_all(command).unwrap();
        let mut response = vec![0; expected.len()];
        self.1.read_exact(&mut response).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&response),
            String::from_utf8_lossy(expected)
        );
    }
}

#[test]
fn rewrite_requires_explicit_config_file() {
    Server::start(None, &[]).check(
        b"CONFIG REWRITE\r\n",
        b"-ERR The server is running without a config file\r\n",
    );
}

#[test]
fn rewrite_round_trips_runtime_values_and_acl_through_real_startup() {
    let path = std::env::temp_dir().join(format!("nazo-rewrite-{}.conf", std::process::id()));
    fs::write(&path, b"# retained\ntimeout 10\nTIMEOUT 20\ndatabases 4\n").unwrap();
    {
        let mut server = Server::start(Some(&path), &["--timeout", "30"]);
        server.check(
            b"CONFIG GET timeout\r\n",
            b"*2\r\n$7\r\ntimeout\r\n$2\r\n30\r\n",
        );
        #[cfg(feature = "search")]
        server.check(b"CONFIG SET search-timeout 741\r\n", b"+OK\r\n");
        #[cfg(feature = "replication")]
        server.check(
            b"CONFIG SET slave-serve-stale-data no slave-ignore-maxmemory no\r\n",
            b"+OK\r\n",
        );
        server.check(b"ACL SETUSER reader on >not-in-clear +ping\r\n", b"+OK\r\n");
        server.check(b"CONFIG SET timeout 42 tracking-table-max-keys 321 requirepass \"a b\\n\\x00\\xff\"\r\n",b"+OK\r\n");
        server.check(b"CONFIG REWRITE\r\n", b"+OK\r\n");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# retained\ndatabases 4\n"));
        assert_eq!(
            text.lines().filter(|l| l.starts_with("timeout ")).count(),
            1
        );
        assert!(!text.contains("not-in-clear"));
        assert!(
            !text
                .lines()
                .any(|line| line.starts_with("search-workers ") || line.starts_with("slave-"))
        );
        #[cfg(feature = "replication")]
        {
            assert!(
                text.lines()
                    .any(|line| line == "replica-serve-stale-data no")
            );
            assert!(
                text.lines()
                    .any(|line| line == "replica-ignore-maxmemory no")
            );
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
        }
        server.check(b"CONFIG REWRITE\r\n", b"+OK\r\n");
        assert_eq!(text, fs::read_to_string(&path).unwrap());
    }
    let mut server = Server::start(Some(&path), &[]);
    server.check(b"PING\r\n", b"-NOAUTH Authentication required.\r\n");
    server.check(b"AUTH \"a b\\n\\x00\\xff\"\r\n", b"+OK\r\n");
    server.check(
        b"CONFIG GET timeout\r\n",
        b"*2\r\n$7\r\ntimeout\r\n$2\r\n42\r\n",
    );
    server.check(
        b"CONFIG GET tracking-table-max-keys\r\n",
        b"*2\r\n$23\r\ntracking-table-max-keys\r\n$3\r\n321\r\n",
    );
    #[cfg(feature = "search")]
    server.check(
        b"CONFIG GET search-timeout\r\n",
        b"*2\r\n$14\r\nsearch-timeout\r\n$3\r\n741\r\n",
    );
    server.check(b"AUTH reader not-in-clear\r\nPING\r\n", b"+OK\r\n+PONG\r\n");
    fs::remove_file(path).unwrap();
}

#[test]
fn invalid_external_edit_does_not_get_overwritten() {
    let path = std::env::temp_dir().join(format!("nazo-edit-{}.conf", std::process::id()));
    fs::write(&path, b"timeout 10\n").unwrap();
    let mut server = Server::start(Some(&path), &[]);
    let edit = b"timeout \"unterminated\n";
    fs::write(&path, edit).unwrap();
    server.check(
        b"CONFIG REWRITE\r\n",
        b"-ERR Rewriting config file: invalid quoted arguments\r\n",
    );
    assert_eq!(fs::read(&path).unwrap(), edit);
    server.check(b"PING\r\n", b"+PONG\r\n");
    fs::remove_file(path).unwrap();
}
