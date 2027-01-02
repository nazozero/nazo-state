use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};

#[path = "support/directory.rs"]
mod directory;

struct Server(Child, TcpStream);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Server {
    fn launch(path: Option<&Path>, extra: &[&str]) -> (Child, String) {
        Self::launch_at(Some("127.0.0.1:0"), path, extra)
    }
    fn launch_at(address: Option<&str>, path: Option<&Path>, extra: &[&str]) -> (Child, String) {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_nazo-state-server"));
        cmd.args(address);
        if let Some(path) = path {
            cmd.arg("--config").arg(path);
        }
        let mut child = cmd
            .args(extra)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        (child, line)
    }
    fn start(path: Option<&Path>, extra: &[&str]) -> Self {
        Self::connect(Self::launch(path, extra))
    }
    fn connect((child, line): (Child, String)) -> Self {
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
fn config_only_startup_and_positional_overrides_select_one_store() {
    let root = directory::Directory::new();
    let config = root.0.join("server.conf");
    let wal = root.0.join("configured store");
    let other = root.0.join("other");
    fs::write(
        &config,
        format!(
            "listen 127.0.0.1:0\nwal-dir \"{}\"\nmaxclients 7\nappendfsync everysec\n",
            wal.display().to_string().replace('\\', "/")
        ),
    )
    .unwrap();
    {
        let mut server = Server::connect(Server::launch_at(None, Some(&config), &[]));
        server.check(
            b"CONFIG GET maxclients\r\n",
            b"*2\r\n$10\r\nmaxclients\r\n$1\r\n7\r\n",
        );
        server.check(
            b"CONFIG GET ack-after-write\r\n",
            b"*2\r\n$15\r\nack-after-write\r\n$2\r\nno\r\n",
        );
        server.check(
            b"SET k v\r\nNZSYNC\r\nCONFIG REWRITE\r\n",
            b"+OK\r\n+OK\r\n+OK\r\n",
        );
        assert!(wal.join("state.wal").exists());
    }
    {
        let mut server = Server::start(Some(&config), &["128", other.to_str().unwrap(), "sync"]);
        server.check(
            b"CONFIG GET maxclients\r\n",
            b"*2\r\n$10\r\nmaxclients\r\n$3\r\n128\r\n",
        );
        server.check(
            b"CONFIG GET appendfsync\r\n",
            b"*2\r\n$11\r\nappendfsync\r\n$6\r\nalways\r\n",
        );
        server.check(b"GET k\r\n", b"$-1\r\n");
        assert!(other.join("state.wal").exists());
    }
    let mut server = Server::connect(Server::launch_at(None, Some(&config), &[]));
    server.check(b"GET k\r\n", b"$1\r\nv\r\n");
}

#[cfg(feature = "disk")]
#[test]
fn file_selects_disk_and_tiered_across_rewrite_and_restart() {
    let root = directory::Directory::new();
    let config = root.0.join("server.conf");
    let store = root.0.join("disk values");
    let dir = store.display().to_string().replace('\\', "/");
    for (mode, expected) in [("disk", 1), ("tiered 4kb", 2), ("disk", 3)] {
        let setting = format!("wal-dir \"{dir}\" {mode}");
        fs::write(&config, format!("listen 127.0.0.1:0\n{setting}\n")).unwrap();
        {
            let mut server = Server::connect(Server::launch_at(None, Some(&config), &[]));
            server.check(
                b"CONFIG GET appendfsync\r\nCONFIG GET ack-after-write\r\n",
                b"*2\r\n$11\r\nappendfsync\r\n$6\r\nalways\r\n*2\r\n$15\r\nack-after-write\r\n$3\r\nyes\r\n",
            );
            server.check(b"INCR k\r\n", format!(":{expected}\r\n").as_bytes());
            server.check(b"CONFIG REWRITE\r\n", b"+OK\r\n");
        }
        assert!(fs::read_to_string(&config).unwrap().contains(&setting));
        let mut server = Server::connect(Server::launch_at(None, Some(&config), &[]));
        server.check(b"GET k\r\n", format!("$1\r\n{expected}\r\n").as_bytes());
    }
    let other = root.0.join("ordinary");
    let mut server = Server::start(Some(&config), &[other.to_str().unwrap()]);
    server.check(
        b"CONFIG GET appendfsync\r\n",
        b"*2\r\n$11\r\nappendfsync\r\n$8\r\neverysec\r\n",
    );
}

#[test]
fn invalid_file_storage_modes_fail_before_opening_the_store() {
    let root = directory::Directory::new();
    let config = root.0.join("server.conf");
    let store = root.0.join("store");
    let dir = store.display().to_string().replace('\\', "/");
    for mode in [
        "unknown",
        "disk 1kb",
        "tiered",
        "tiered 0",
        "tiered 1kb extra",
        "disk\nappendfsync everysec",
        "tiered 1kb\nack-after-write no",
        #[cfg(not(feature = "disk"))]
        "disk",
        #[cfg(not(feature = "disk"))]
        "tiered 1kb",
    ] {
        fs::write(&config, format!("wal-dir \"{dir}\" {mode}\n")).unwrap();
        let (mut child, line) = Server::launch(Some(&config), &[]);
        if !line.is_empty() {
            let _ = child.kill();
        }
        let status = child.wait().unwrap();
        assert!(line.is_empty() && !status.success(), "{mode}");
        assert!(!store.exists());
    }
}

#[cfg(feature = "disk")]
#[test]
fn disk_rewrite_round_trips_only_available_options() {
    let root = directory::Directory::new();
    let config = root.0.join("server.conf");
    let data = root.0.join("store");
    let dir = data.to_str().unwrap();
    fs::write(&config, b"# disk configuration\n").unwrap();
    for args in [&[dir, "disk"][..], &[dir, "tiered", "4kb"][..]] {
        {
            let mut server = Server::start(Some(&config), args);
            server.check(b"CONFIG GET search-*\r\n", b"*0\r\n");
            server.check(
                b"CONFIG SET timeout 2 search-min-stem-len 4\r\n",
                b"-ERR Unknown option or number of arguments for CONFIG SET - 'search-min-stem-len'\r\n",
            );
            server.check(
                b"CONFIG SET timeout 45\r\nSET k v\r\nCONFIG REWRITE\r\n",
                b"+OK\r\n+OK\r\n+OK\r\n",
            );
        }
        Server::start(Some(&config), args).check(
            b"CONFIG GET timeout\r\nGET k\r\n",
            b"*2\r\n$7\r\ntimeout\r\n$2\r\n45\r\n$1\r\nv\r\n",
        );
    }
}

#[cfg(feature = "disk")]
#[test]
fn disk_validates_effective_snapshot_name_before_opening() {
    let root = directory::Directory::new();
    let path = root.0.join("server.conf");
    let data = root.0.join("store");
    fs::write(&path, b"dbfilename state.wal\n").unwrap();
    let opts = ["--wal-dir", data.to_str().unwrap(), "tiered", "1kb"];
    let (mut child, line) = Server::launch(Some(&path), &opts);
    if !line.is_empty() {
        let _ = child.kill();
    }
    let output = child.wait_with_output().unwrap();
    assert!(line.is_empty() && !output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("dbfilename is reserved"));
    assert!(!data.exists());

    let mut args = opts.to_vec();
    args.extend(["--dbfilename", "snapshot.rdb"]);
    let mut server = Server::start(Some(&path), &args);
    server.check(
        b"CONFIG GET dbfilename\r\n",
        b"*2\r\n$10\r\ndbfilename\r\n$12\r\nsnapshot.rdb\r\n",
    );
    assert!(data.join("state.wal").is_file());
}

#[test]
fn rewrite_requires_explicit_config_file() {
    Server::start(None, &[]).check(
        b"CONFIG REWRITE\r\n",
        b"-ERR The server is running without a config file\r\n",
    );
}

#[test]
fn timeout_bounds_match_startup_runtime_and_rewrite() {
    const MAX: &[u8] = b"*2\r\n$7\r\ntimeout\r\n$10\r\n2147483647\r\n";
    let path = std::env::temp_dir().join(format!("nazo-timeout-{}.conf", std::process::id()));
    for invalid in ["2147483648", "-1"] {
        fs::write(&path, format!("timeout {invalid}\n")).unwrap();
        for (file, extra) in [
            (Some(path.as_path()), &[][..]),
            (None, &["--timeout", invalid][..]),
        ] {
            let (mut child, line) = Server::launch(file, extra);
            if !line.is_empty() {
                let _ = child.kill();
            }
            let output = child.wait_with_output().unwrap();
            assert!(line.is_empty() && !output.status.success(), "{invalid}");
            let error = String::from_utf8_lossy(&output.stderr);
            assert!(error.contains("between 0 and 2147483647"), "{error}");
        }
    }
    {
        // The explicit CLI value wins over the invalid directive in the file.
        let mut server = Server::start(Some(&path), &["--timeout", "2147483647"]);
        server.check(b"CONFIG GET timeout\r\n", MAX);
        server.check(b"CONFIG SET timeout 2147483647\r\n", b"+OK\r\n");
        for invalid in ["2147483648", "-1"] {
            server.check(
                format!("CONFIG SET maxclients 123 timeout {invalid}\r\n").as_bytes(),
                b"-ERR CONFIG SET failed (possibly related to argument 'timeout') - argument must be between 0 and 2147483647 inclusive\r\n",
            );
            server.check(
                b"CONFIG GET maxclients\r\n",
                b"*2\r\n$10\r\nmaxclients\r\n$5\r\n10000\r\n",
            );
            server.check(b"CONFIG GET timeout\r\n", MAX);
        }
        server.check(b"CONFIG REWRITE\r\n", b"+OK\r\n");
    }
    let mut server = Server::start(Some(&path), &[]);
    server.check(b"CONFIG GET timeout\r\n", MAX);
    server.check(b"CONFIG SET timeout 0\r\n", b"+OK\r\n");
    fs::remove_file(path).unwrap();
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

#[test]
fn external_acl_survives_rewrite_and_failed_acl_save() {
    let config = std::env::temp_dir().join(format!("nazo-acl-{}.conf", std::process::id()));
    let acl = config.with_extension("users with spaces");
    let neighbor = config.with_extension("tmp");
    fs::write(&config, b"").unwrap();
    fs::write(&acl, b"user default on >secret ~* &* +@all\n").unwrap();
    fs::write(&neighbor, b"unrelated").unwrap();
    {
        let mut server = Server::start(Some(&config), &["--aclfile", acl.to_str().unwrap()]);
        server.check(b"AUTH secret\r\n", b"+OK\r\n");
        server.check(b"ACL SETUSER reader on >reader-pass +ping\r\n", b"+OK\r\n");
        server.check(b"ACL SAVE\r\nCONFIG REWRITE\r\n", b"+OK\r\n+OK\r\n");
        let saved = fs::read(&acl).unwrap();
        assert_eq!(fs::read(&neighbor).unwrap(), b"unrelated");
        assert!(!fs::read_to_string(&config).unwrap().contains("user reader"));
        server.check(b"ACL SETUSER reader \"~key\\npattern\"\r\n", b"+OK\r\n");
        server.check(
            b"ACL SAVE\r\n",
            b"-ERR cannot represent ACL user in file\r\n",
        );
        assert_eq!(fs::read(&acl).unwrap(), saved);
    }
    let mut server = Server::start(Some(&config), &[]);
    server.check(b"PING\r\n", b"-NOAUTH Authentication required.\r\n");
    server.check(b"AUTH reader reader-pass\r\nPING\r\n", b"+OK\r\n+PONG\r\n");
    for path in [config, acl, neighbor] {
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn option_like_credentials_and_filenames_remain_values() {
    let path = std::env::temp_dir().join(format!("nazo-flags-{}.conf", std::process::id()));
    fs::write(&path, b"requirepass original\n").unwrap();
    {
        let mut server = Server::start(Some(&path), &["--requirepass", "--timeout"]);
        server.check(b"AUTH --timeout\r\n", b"+OK\r\n");
        server.check(
            b"CONFIG SET dbfilename --timeout\r\nCONFIG REWRITE\r\n",
            b"+OK\r\n+OK\r\n",
        );
    }
    let mut server = Server::start(Some(&path), &[]);
    server.check(b"AUTH --timeout\r\n", b"+OK\r\n");
    server.check(
        b"CONFIG GET dbfilename\r\n",
        b"*2\r\n$10\r\ndbfilename\r\n$9\r\n--timeout\r\n",
    );
    fs::remove_file(path).unwrap();
}
