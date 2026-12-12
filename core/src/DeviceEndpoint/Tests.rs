use super::*;
use ArmillaryProtocol::DeviceEndpointAddress;

fn Vector() -> (
    DeviceEndpointProfile,
    DeviceHello,
    DeviceHelloProof,
    [u8; 32],
) {
    let Vector: serde_json::Value = serde_json::from_str(include_str!(
        "../../../vendor/armillaryProtocolRust/deviceHello.json"
    ))
    .unwrap();
    let Hello = DeviceHello::Decode(Vector["Request"].to_string().as_bytes()).unwrap();
    let Proof = DeviceHelloProof::Decode(Vector["Proof"].to_string().as_bytes()).unwrap();
    let mut Keys = Vector["PublicKeys"].clone();
    Keys["HostId"] = Vector["Proof"]["Host"]["HostId"].clone();
    let Profile = DeviceEndpointProfile {
        Address: DeviceEndpointAddress::Parse("192.168.10.100:8643").unwrap(),
        Trust: serde_json::from_value(Keys).unwrap(),
    };
    let mut Binding = [0; 32];
    hex::decode_to_slice(Vector["Binding"].as_str().unwrap(), &mut Binding).unwrap();
    (Profile, Hello, Proof, Binding)
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn SandboxRequiresAnIndependentPinBeforeOpeningAnyPort() {
    let (mut Profile, ..) = Vector();
    Profile.Trust.SpkiSha256 = None;
    assert!(matches!(
        Sandbox::Connect(&Profile, Sandbox::Port::Calls, Duration::from_secs(1)).await,
        Err(Failure::Profile)
    ));
    let Request = ArmillaryProtocol::DevicePairingIssue {
        Purpose: ArmillaryProtocol::DevicePairingPurpose::New,
        Rejoin: None,
    };
    assert_eq!(
        Sandbox::ReceivePairing(&Profile, &Request, Duration::from_secs(1))
            .await
            .unwrap_err(),
        Failure::Profile
    );
}

#[test]
fn OnlyBothIndependentSignaturesOnTheCurrentTranscriptAreAccepted() {
    let (Profile, Hello, Proof, Binding) = Vector();
    let Trust = &Profile.Trust;
    Verify(Trust, &Hello, &Proof, &Binding).unwrap();
    let mut Other = Binding;
    Other[0] ^= 1;
    assert_eq!(Verify(Trust, &Hello, &Proof, &Other), Err(Failure::Hello));
    let mut Changed = Hello.clone();
    Changed.Challenge = hex::encode([1; 32]);
    assert!(Verify(Trust, &Changed, &Proof, &Binding).is_err());
    let mut Changed = Trust.clone();
    Changed.HostId = "00000000-0000-0000-0000-000000000000".into();
    assert!(Verify(&Changed, &Hello, &Proof, &Binding).is_err());
    for Classical in [true, false] {
        let mut Bad = Proof.clone();
        let Signature = if Classical {
            &mut Bad.Ed25519
        } else {
            &mut Bad.MlDsa65
        };
        *Signature = "0".repeat(Signature.len());
        assert!(Verify(Trust, &Hello, &Bad, &Binding).is_err());
        let mut Bad = Trust.clone();
        let Key = if Classical {
            &mut Bad.Ed25519
        } else {
            &mut Bad.MlDsa65
        };
        *Key = "0".repeat(Key.len());
        assert!(Verify(&Bad, &Hello, &Proof, &Binding).is_err());
    }
}

#[test]
fn DedicatedProviderIsIsolatedAndHasOnlyTheHybridGroup() {
    let (Profile, ..) = Vector();
    let Config = Certificate::Configuration(&Profile).unwrap();
    assert!(!Config.enable_early_data);
    assert_eq!(Config.alpn_protocols, [DeviceTransportAlpn.as_bytes()]);
    let Groups = &Config.crypto_provider().kx_groups;
    assert_eq!(Groups.len(), 1);
    assert_eq!(Groups[0].name().as_str(), Some(DeviceTransportKeyExchange));
    reqwest::Client::builder().build().unwrap();
}

#[tokio::test]
async fn PlaintextPeerReceivesOnlyTlsAndNoBusinessRequest() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let Listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (mut Profile, ..) = Vector();
    Profile.Address =
        DeviceEndpointAddress::Parse(&Listener.local_addr().unwrap().to_string()).unwrap();
    let Peer = tokio::spawn(async move {
        let (mut Socket, _) = Listener.accept().await.unwrap();
        let mut Bytes = vec![0; 8192];
        let Size = Socket.read(&mut Bytes).await.unwrap();
        assert_eq!(Bytes[0], 0x16);
        assert!(!Bytes[..Size].windows(6).any(|W| W == b"Bearer"));
        Socket
            .write_all(b"HTTP/1.1 302 Found\r\nLocation: http://localhost\r\n\r\n")
            .await
            .unwrap();
    });
    assert!(matches!(
        Connection::Connect(&Profile, Duration::from_secs(5)).await,
        Err(Failure::Tls)
    ));
    Peer.await.unwrap();
}

#[cfg(unix)]
mod Loopback {
    mod Proxy;
    use super::*;
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair, ML_DSA_65_SIGNING, PqdsaKeyPair};
    use sha2::{Digest, Sha256};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_rustls::{
        TlsAcceptor,
        rustls::{
            self, ServerConfig,
            crypto::aws_lc_rs::{default_provider, kx_group},
            pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject},
        },
    };

    struct Host {
        Ed: Ed25519KeyPair,
        Pq: PqdsaKeyPair,
        Leaf: CertificateDer<'static>,
        Key: PrivateKeyDer<'static>,
    }
    impl Host {
        fn New() -> Self {
            let Dir = tempfile::tempdir().unwrap();
            let Result = std::process::Command::new("openssl")
                .current_dir(Dir.path())
                .args([
                    "req",
                    "-x509",
                    "-newkey",
                    "ed25519",
                    "-nodes",
                    "-keyout",
                    "key.pem",
                    "-out",
                    "leaf.pem",
                    "-subj",
                    "/CN=localhost",
                    "-addext",
                    "basicConstraints=critical,CA:FALSE",
                    "-addext",
                    "subjectAltName=DNS:localhost",
                    "-days",
                    "1",
                ])
                .output()
                .unwrap();
            assert!(Result.status.success());
            Self {
                Ed: Ed25519KeyPair::generate().unwrap(),
                Pq: PqdsaKeyPair::generate(&ML_DSA_65_SIGNING).unwrap(),
                Leaf: CertificateDer::from_pem_file(Dir.path().join("leaf.pem")).unwrap(),
                Key: PrivateKeyDer::from_pem_file(Dir.path().join("key.pem")).unwrap(),
            }
        }
        fn Trust(&self) -> DeviceEndpointTrust {
            let Leaf = rustls::server::ParsedCertificate::try_from(&self.Leaf).unwrap();
            DeviceEndpointTrust {
                HostId: "12345678-1234-1234-1234-123456789012".into(),
                Ed25519: hex::encode(self.Ed.public_key().as_ref()),
                MlDsa65: hex::encode(self.Pq.public_key().as_ref()),
                SpkiSha256: Some(hex::encode(Sha256::digest(
                    Leaf.subject_public_key_info().as_ref(),
                ))),
            }
        }
        fn Acceptor(&self, Classic: bool) -> TlsAcceptor {
            let mut Provider = default_provider();
            Provider.kx_groups = if Classic {
                vec![kx_group::X25519]
            } else {
                vec![kx_group::X25519MLKEM768]
            };
            let mut Config = ServerConfig::builder_with_provider(Provider.into())
                .with_protocol_versions(&[&rustls::version::TLS13])
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(vec![self.Leaf.clone()], self.Key.clone_key())
                .unwrap();
            Config.alpn_protocols = vec![DeviceTransportAlpn.as_bytes().to_vec()];
            TlsAcceptor::from(Arc::new(Config))
        }
    }

    use std::sync::Arc;
    #[tokio::test]
    async fn OrdinaryHttpsStillAcceptsClassicKeyExchangeAfterDeviceConfiguration() {
        let (Profile, ..) = Vector();
        let _Config = Certificate::Configuration(&Profile).unwrap();
        let Host = Host::New();
        let Listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let Address = Listener.local_addr().unwrap();
        let mut Provider = default_provider();
        Provider.kx_groups = vec![kx_group::X25519];
        let Config = ServerConfig::builder_with_provider(Provider.into())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![Host.Leaf.clone()], Host.Key.clone_key())
            .unwrap();
        let Peer = tokio::spawn(async move {
            let (Socket, _) = Listener.accept().await.unwrap();
            let mut Tls = TlsAcceptor::from(Arc::new(Config))
                .accept(Socket)
                .await
                .unwrap();
            let mut Request = [0; 4096];
            assert!(Tls.read(&mut Request).await.unwrap() > 0);
            Tls.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            Tls.shutdown().await.unwrap();
        });
        let Client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .resolve("localhost", Address)
            .add_root_certificate(reqwest::Certificate::from_der(Host.Leaf.as_ref()).unwrap())
            .build()
            .unwrap();
        assert_eq!(
            Client
                .get(format!("https://localhost:{}/", Address.port()))
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::NO_CONTENT
        );
        Peer.await.unwrap();
    }

    #[tokio::test]
    async fn OnlyAnIndependentlyPinnedSelfSignedLeafCanReachHello() {
        let Host = Host::New();
        #[derive(Debug)]
        struct Later;
        impl rustls::time_provider::TimeProvider for Later {
            fn current_time(&self) -> Option<rustls::pki_types::UnixTime> {
                use rustls::pki_types::UnixTime;
                Some(UnixTime::since_unix_epoch(Duration::from_secs(
                    UnixTime::now().as_secs() + 172800,
                )))
            }
        }
        for Mode in [
            "Classic",
            "Certificate",
            "MissingPin",
            "WrongPin",
            "Expired",
        ] {
            let (mut Profile, ..) = Vector();
            Profile.Trust = Host.Trust();
            match Mode {
                "Certificate" => Profile.Trust.SpkiSha256 = Host::New().Trust().SpkiSha256,
                "MissingPin" => Profile.Trust.SpkiSha256 = None,
                "WrongPin" => Profile.Trust.SpkiSha256 = Some("0".repeat(64)),
                _ => {}
            }
            let (Client, Server) = tokio::io::duplex(64 * 1024);
            let Acceptor = Host.Acceptor(Mode == "Classic");
            let mut Config = Certificate::Configuration(&Profile).unwrap();
            if Mode == "Expired" {
                Arc::make_mut(&mut Config).time_provider = Arc::new(Later);
            }
            let (Result, Peer) = tokio::join!(
                Connection::Handshake(&Profile, Config, Client),
                Acceptor.accept(Server)
            );
            assert!(matches!(Result, Err(Failure::Tls)), "{Mode}");
            assert!(Peer.is_err());
        }
    }

    #[tokio::test]
    async fn ANewConnectionNeedsAFreshProofBeforeAnySecret() {
        let Host = Host::New();
        let (mut Profile, ..) = Vector();
        Profile.Trust = Host.Trust();
        let Config = Certificate::Configuration(&Profile).unwrap();
        let mut Previous = None;
        let mut Challenges = std::collections::BTreeSet::new();
        for Mode in [
            "Valid",
            "Replay",
            "OtherChannel",
            "WrongPurpose",
            "SingleSignature",
            "Redirect",
            "TooLarge",
        ] {
            let (Client, Server) = tokio::io::duplex(64 * 1024);
            let Peer = async {
                let mut Tls = Host.Acceptor(false).accept(Server).await.unwrap();
                let mut Binding = Tls
                    .get_ref()
                    .1
                    .export_keying_material(
                        [0u8; 32],
                        DeviceTransportBindingLabel.as_bytes(),
                        Some(&[]),
                    )
                    .unwrap();
                let mut Request = vec![0; 4096];
                let mut N = 0;
                let Hello = loop {
                    let Read = Tls.read(&mut Request[N..]).await.unwrap();
                    assert_ne!(Read, 0);
                    N += Read;
                    let Some(Offset) = Request[..N].windows(4).position(|W| W == b"\r\n\r\n")
                    else {
                        continue;
                    };
                    let Headers = std::str::from_utf8(&Request[..Offset])
                        .unwrap()
                        .to_ascii_lowercase();
                    assert!(Headers.starts_with("post /api/v3/deviceendpoint/hello http/1.1"));
                    assert!(!Headers.contains("authorization"));
                    if let Ok(Hello) = DeviceHello::Decode(&Request[Offset + 4..N]) {
                        break Hello;
                    }
                };
                assert!(Challenges.insert(Hello.Challenge.clone()));
                let Device = ArmillaryProtocol::DeviceHost {
                    HostId: Profile.Trust.HostId.clone(),
                    Capabilities: 0,
                };
                if Mode == "OtherChannel" {
                    // A TLS-terminating intermediary can relay this very
                    // challenge, but its upstream connection has a different exporter.
                    let (Front, Back) = tokio::io::duplex(64 * 1024);
                    let Connector = TlsConnector::from(Config.clone());
                    let Acceptor = Host.Acceptor(false);
                    let (Client, Server) = tokio::join!(
                        Connector.connect(
                            ServerName::try_from(Profile.Address.Host.clone()).unwrap(),
                            Front
                        ),
                        Acceptor.accept(Back)
                    );
                    let _Client = Client.unwrap();
                    let Upstream = Server.unwrap();
                    let Other = Upstream
                        .get_ref()
                        .1
                        .export_keying_material(
                            [0u8; 32],
                            DeviceTransportBindingLabel.as_bytes(),
                            Some(&[]),
                        )
                        .unwrap();
                    assert!(Other != Binding);
                    Binding = Other;
                }
                let mut Input = Hello.SigningInput(&Device, &Binding).unwrap();
                if Mode == "WrongPurpose" {
                    Input[2] ^= 1;
                }
                let mut Pq = vec![0; ML_DSA_65_SIGNING.signature_len()];
                Host.Pq.sign(&Input, &mut Pq).unwrap();
                if Mode == "SingleSignature" {
                    Pq[0] ^= 1;
                }
                let Proof = DeviceHelloProof {
                    Host: Device,
                    Ed25519: hex::encode(Host.Ed.sign(&Input).as_ref()),
                    MlDsa65: hex::encode(Pq),
                };
                let mut Body = serde_json::to_string(&Proof).unwrap();
                if Mode == "Valid" {
                    Previous = Some(Body.clone());
                }
                if Mode == "Replay" {
                    Body = Previous.take().unwrap();
                }
                if Mode == "TooLarge" {
                    Body.push_str(&" ".repeat(8192));
                }
                let Status = if Mode == "Redirect" {
                    "307 Temporary Redirect\r\nLocation: https://other.invalid/"
                } else {
                    "200 OK"
                };
                let Answer = format!(
                    "HTTP/1.1 {Status}\r\n{ProtocolHeader}: {CurrentProtocolVersion}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{Body}",
                    Body.len()
                );
                Tls.write_all(Answer.as_bytes()).await.unwrap();
                let mut Next = [0u8; 4096];
                let Read = Tls.read(&mut Next).await.unwrap_or(0);
                if Mode == "Valid" {
                    assert!(String::from_utf8_lossy(&Next[..Read]).contains("Bearer arm_pair_"));
                    Tls.write_all(b"HTTP/1.1 204 No Content\r\n\r\n")
                        .await
                        .unwrap();
                } else {
                    assert_eq!(Read, 0, "{Mode}");
                }
            };
            let Client = async {
                let Connection = Connection::Handshake(&Profile, Config.clone(), Client).await;
                if let Ok(mut Connection) = Connection {
                    use ArmillaryProtocol::{
                        DeviceJoin, DevicePairingIssue, DevicePairingIssued, DevicePairingPurpose,
                        DevicePlatform,
                    };
                    let Grant = DevicePairingIssued {
                        PairingId: "a".repeat(16),
                        HostId: Profile.Trust.HostId.clone(),
                        Target: DevicePairingIssue {
                            Purpose: DevicePairingPurpose::New,
                            Rejoin: None,
                        },
                        Credential: format!("arm_pair_{}_{}", "a".repeat(16), "b".repeat(64)),
                        ExpiresAt: "2099-01-01T00:00:00Z".into(),
                    };
                    let mut Join = DeviceJoin {
                        Name: "test".into(),
                        Platform: DevicePlatform::Linux,
                        Capabilities: None,
                        Rejoin: Some("other".into()),
                    };
                    let Timeout = Duration::from_secs(3);
                    assert_eq!(
                        Connection
                            .Redeem(Grant.clone(), &Join, Timeout)
                            .await
                            .unwrap_err(),
                        Failure::Profile
                    );
                    Join.Rejoin = None;
                    assert_eq!(
                        Connection.Redeem(Grant, &Join, Timeout).await.unwrap_err(),
                        Failure::OutcomeUnknown
                    );
                    assert_eq!(Mode, "Valid");
                } else {
                    assert_ne!(Mode, "Valid");
                }
            };
            tokio::time::timeout(Duration::from_secs(5), async {
                tokio::join!(Peer, Client);
            })
            .await
            .unwrap();
        }
    }
}
