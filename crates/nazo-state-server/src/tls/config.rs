//! One TLS policy per server process. No protocol detection or plaintext downgrade.
use rustls::{
    ClientConfig, RootCertStore, ServerConfig,
    pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
    server::WebPkiClientVerifier,
    sign::{CertifiedKey, SingleCertAndKey},
};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    sync::{Arc, OnceLock},
};

pub(super) struct Policy {
    pub server: Arc<ServerConfig>,
    mutual: bool,
    #[cfg(feature = "cluster")]
    pub bus: Arc<ServerConfig>,
    pub client: Arc<ClientConfig>,
}

pub(super) static POLICY: OnceLock<Policy> = OnceLock::new();

pub(crate) fn configure(args: &mut Vec<OsString>) -> Result<(), Box<dyn std::error::Error>> {
    let mut flags = BTreeMap::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].to_str() {
            Some(name) if name.starts_with("--tls-") => {
                let name = name.to_owned();
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| format!("missing {name} value"))?
                    .clone();
                if flags.insert(name.clone(), value).is_some() {
                    return Err(format!("duplicate {name}").into());
                }
                args.drain(i..i + 2);
            }
            Some("--replicaof") => i += 3,
            Some("--sentinel") => i += 1,
            Some(flag) if flag.starts_with("--") => i += 2,
            _ => i += 1,
        }
    }
    if flags.is_empty() {
        return Ok(());
    }
    let cert = flags
        .remove("--tls-cert-file")
        .ok_or("missing --tls-cert-file")?;
    let key = flags
        .remove("--tls-key-file")
        .ok_or("missing --tls-key-file")?;
    let ca = flags
        .remove("--tls-ca-cert-file")
        .ok_or("missing --tls-ca-cert-file")?;
    let client_ca = flags.remove("--tls-client-ca-cert-file");
    let auth = flags
        .remove("--tls-auth-clients")
        .unwrap_or_else(|| "yes".into());
    let mut provider = rustls_pure::provider();
    match flags
        .remove("--tls-hybrid")
        .unwrap_or_else(|| "prefer".into())
        .to_str()
    {
        Some("prefer") => {}
        Some("require") => provider
            .kx_groups
            .retain(|group| group.name() == rustls::NamedGroup::X25519MLKEM768),
        _ => return Err("--tls-hybrid requires prefer or require".into()),
    }
    if let Some(name) = flags.keys().next() {
        return Err(format!("unknown TLS option {name}").into());
    }
    let provider = Arc::new(provider);
    let certs = CertificateDer::pem_file_iter(&cert)?.collect::<Result<Vec<_>, _>>()?;
    let key = PrivateKeyDer::from_pem_file(&key)?;
    let identity = CertifiedKey::from_der(certs, key, &provider)?;
    // This provider does not expose SigningKey::public_key. Check the actual
    // signer against the leaf before binding either listener.
    let algorithms = &provider.signature_verification_algorithms;
    let signer = identity
        .key
        .choose_scheme(&algorithms.supported_schemes())
        .ok_or("unsupported TLS signing key")?;
    let leaf = webpki::EndEntityCert::try_from(identity.end_entity_cert()?)?;
    let probe = b"Nazo-State TLS startup identity check";
    let signature = signer.sign(probe)?;
    if !algorithms.mapping.iter().any(|(scheme, algs)| {
        *scheme == signer.scheme()
            && algs
                .iter()
                .any(|alg| leaf.verify_signature(*alg, probe, &signature).is_ok())
    }) {
        return Err("TLS private key does not match certificate".into());
    }
    let identity = Arc::new(SingleCertAndKey::from(identity));
    let mut roots = RootCertStore::empty();
    for certificate in CertificateDer::pem_file_iter(&ca)? {
        roots.add(certificate?)?;
    }
    if roots.is_empty() {
        return Err("empty TLS trust store".into());
    }
    let roots = Arc::new(roots);
    let mut clients = roots.clone();
    if let Some(path) = client_ca {
        let mut count = 0;
        for certificate in CertificateDer::pem_file_iter(path)? {
            Arc::make_mut(&mut clients).add(certificate?)?;
            count += 1;
        }
        if count == 0 {
            return Err("empty TLS client CA file".into());
        }
    }
    let server = |mode: &str, trust: Arc<RootCertStore>| -> Result<_, Box<dyn std::error::Error>> {
        let builder = ServerConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])?;
        let builder = match mode {
            "no" => builder.with_no_client_auth(),
            "optional" | "yes" => {
                let verifier = WebPkiClientVerifier::builder_with_provider(trust, provider.clone());
                let verifier = if mode == "optional" {
                    verifier.allow_unauthenticated()
                } else {
                    verifier
                };
                builder.with_client_cert_verifier(verifier.build()?)
            }
            _ => return Err("--tls-auth-clients requires yes, optional or no".into()),
        };
        Ok(Arc::new(builder.with_cert_resolver(identity.clone())))
    };
    let server_config = server(
        auth.to_str().ok_or("invalid TLS client authentication")?,
        clients,
    )?;
    #[cfg(feature = "cluster")]
    let bus = server("yes", roots.clone())?;
    let client = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_root_certificates(roots)
        .with_client_cert_resolver(identity);
    POLICY
        .set(Policy {
            server: server_config,
            mutual: auth == "yes",
            #[cfg(feature = "cluster")]
            bus,
            client: Arc::new(client),
        })
        .map_err(|_| "TLS already configured")?;
    Ok(())
}

pub(crate) fn enabled() -> bool {
    POLICY.get().is_some()
}

pub(crate) fn mutual() -> bool {
    POLICY.get().is_some_and(|policy| policy.mutual)
}
