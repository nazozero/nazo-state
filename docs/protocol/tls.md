# TLS transport

Build the server with the optional `tls` feature. The default build uses TCP
directly and does not link a TLS provider. In a TLS-capable build without
TLS options, workers still use the native TCP connection layout. They select
the transport once at startup.

```sh
cargo build --release --locked -p nazo-state-server --features tls
target/release/nazo-state-server 127.0.0.1:6380 \
  --tls-cert-file node.pem --tls-key-file node.key --tls-ca-cert-file nodes-ca.pem
redis-cli -h 127.0.0.1 -p 6380 --tls --cacert nodes-ca.pem \
  --cert client.pem --key client.key PING
```

The address selects one listener. All addresses support plaintext when no TLS options are set. Supplying TLS options requires all three
files and makes the listener TLS-only. There is no plaintext fallback. The
same settings work in a server config file without the leading `--`. Restart
the process to rotate certificates. CONFIG REWRITE preserves file directives.

## Certificates and trust

Use a PEM chain with the leaf first and an unencrypted PKCS#8 key readable
only by the service account. ECDSA P-256 is a practical choice. Nodes present
the same identity as clients and servers, so allow both serverAuth and
clientAuth. Include every advertised node IP in its certificate's IP subject
alternative names. Outbound links verify the destination IP after resolution.
A DNS-only certificate will fail that check.

| Option | Effect |
| --- | --- |
| `tls-ca-cert-file` | Trust roots for node connections, outbound servers and incoming clients. Use a private node CA. |
| `tls-client-ca-cert-file` | Additional application client roots for the RESP listener only. These cannot authorize cluster bus peers. |
| `tls-auth-clients yes` | Default. Require and verify client certificates. |
| `tls-auth-clients optional` | Allow clients without certificates. Verify any certificate presented. |
| `tls-auth-clients no` | Server authentication only. |
| `tls-hybrid prefer` | Default. Prefer X25519MLKEM768 and allow classical TLS 1.3 groups. |
| `tls-hybrid require` | Offer and accept only X25519MLKEM768, including on outbound connections. |

TLS certificates authenticate a connection. Configure ACLs and AUTH separately
for database permissions. A certificate does not select a database user.
Restrict the bus port to nodes. The cluster bus always requires mutual TLS
when TLS is configured, even if client authentication is off for RESP.
The cluster secret and node checks still apply.

## Coverage and interoperability

One process policy covers RESP2/3, replication, Sentinel, MIGRATE, cluster
gossip and slot transfer, distributed search and time-series peer requests.
Configure both ends before connecting. The native slot protocol and the
[time-series peer requirements](redis-compatibility.md#time-series-shard-queries) are unchanged.

The optional transport uses [rustls with AWS-LC](https://rustls.dev/docs/rustls/manual/_05_defaults/index.html).
TLS requires a native toolchain. The Linux GNU server also builds jemalloc
by default. Disable both native dependencies for a Rust-only build as
described in the [build instructions](../../README.md). TLS 1.3 accepts
RSA, ECDSA and Ed25519 certificates supported by this provider. Hybrid key
exchange protects session key establishment. Certificate signatures remain
classical. This build does not enable FIPS mode.

For a release archive with the TLS-specific third-party notices, run
`python3 -B tools/pgo/release.py --tls`. Its output goes under
`target/official/tls/`, separately from plaintext releases.
Install both executables from the native Linux PGO archive in the same
administrator-controlled directory. Use `nazo-state-server` for both
protocols. It serves plaintext directly and starts `nazo-state-server-tls`
only for TLS options on the command line or in the config. The companion
reads the configuration again and refuses to start without TLS on this
handoff. Replace the pair as a unit. See the
[release guide](../../tools/pgo/README.md) for fallback builds.

Run `python3 -B tools/redis_compat/tls_transport.py target/release/nazo-state-server`
with OpenSSL installed. OpenSSL 3.5 or later also checks the negotiated
hybrid group. An optional second argument identifies a TLS-enabled Redis
server for the remote read-only script test.
