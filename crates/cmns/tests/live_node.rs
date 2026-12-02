#[test]
#[ignore = "requires COMMONS_APP_CMN_BIN from the reviewed node; runs a disposable same-user node"]
fn real_node_cli_interoperability() {
    #[cfg(unix)]
    live::run();
    #[cfg(not(unix))]
    panic!("the real-node gate requires Unix local admin sockets");
}

#[cfg(unix)]
mod live {
    use std::{
        fs::{self, File, OpenOptions},
        io::{Read, Write},
        net::UdpSocket,
        os::unix::fs::{DirBuilderExt, OpenOptionsExt},
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
        str::FromStr,
        thread,
        time::{Duration, Instant, SystemTime, UNIX_EPOCH},
    };

    use commons_node_client::local::local_admin_call;
    use iroh::{EndpointAddr, SecretKey};
    use iroh_tickets::endpoint::EndpointTicket;
    use serde_json::{json, Value};
    use sha2::{Digest, Sha256};

    const NODE_COMMIT: &str = "3dcb9f535199bb102e7e9ce4b3d4b1e2ac2e93e5";
    const EXPECTED_CHECKS: &[&str] = &[
        "version",
        "whoami",
        "node status",
        "node status human",
        "api status without sidecar",
        "dataset list",
        "dataset list cursor",
        "dataset show",
        "cap list",
        "cap list cursor",
        "cap show dataset",
        "cap show plugin",
        "dataset show invalid namespace",
        "node status unenrolled key",
        "sidecar status absent",
        "cap list stopped node",
    ];

    struct Process(Child);

    impl Drop for Process {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    struct Fixture {
        root: PathBuf,
        data: PathBuf,
        node: Option<Process>,
    }

    impl Fixture {
        fn new() -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = PathBuf::from(format!("/tmp/cmns-live-{}-{stamp}", std::process::id()));
            fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
            Self {
                data: root.join("node"),
                root,
                node: None,
            }
        }

        fn command(&self, program: &Path, args: &[&str], expected: i32) -> String {
            let stdout = self.root.join("child.stdout");
            let stderr = self.root.join("child.stderr");
            println!("child: {} {}", program.display(), args.join(" "));
            let mut child = Process(
                Command::new(program)
                    .args(args)
                    .current_dir(&self.root)
                    .env("HOME", &self.root)
                    .stdin(Stdio::null())
                    .stdout(File::create(&stdout).unwrap())
                    .stderr(File::create(&stderr).unwrap())
                    .spawn()
                    .expect("start prebuilt child"),
            );
            let deadline = Instant::now() + Duration::from_secs(90);
            let status = loop {
                if let Some(status) = child.0.try_wait().unwrap() {
                    break Some(status);
                }
                if Instant::now() >= deadline {
                    child.0.kill().unwrap();
                    child.0.wait().unwrap();
                    break None;
                }
                thread::sleep(Duration::from_millis(50));
            };
            let output = fs::read_to_string(stdout).unwrap();
            let errors = fs::read_to_string(stderr).unwrap();
            print!("{output}");
            eprint!("{errors}");
            assert!(!output.contains("SKIPPED") && !errors.contains("SKIPPED"));
            assert_eq!(
                status.expect("child exceeded 90 seconds").code(),
                Some(expected)
            );
            if expected == 0 {
                output
            } else {
                errors
            }
        }

        fn cmns(&self, args: &[&str]) -> Value {
            serde_json::from_str(&self.command(Path::new(env!("CARGO_BIN_EXE_cmns")), args, 0))
                .expect("cmns must emit JSON")
        }

        fn refused(&self, args: &[&str]) -> String {
            self.command(Path::new(env!("CARGO_BIN_EXE_cmns")), args, 1)
        }

        fn local(&self, runtime: &tokio::runtime::Runtime, method: &str, params: Value) -> Value {
            runtime.block_on(async {
                tokio::time::timeout(
                    Duration::from_secs(15),
                    local_admin_call(&self.data, method, params),
                )
                .await
                .expect("local RPC timed out")
                .expect("local RPC failed")
            })
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            drop(self.node.take());
            if thread::panicking() {
                if let Ok(log) = fs::read_to_string(self.root.join("node.log")) {
                    eprintln!("fixture node log:\n{log}");
                }
            }
            if let Err(error) = fs::remove_dir_all(&self.root) {
                assert!(
                    thread::panicking(),
                    "fixture cleanup failed for {}: {error}",
                    self.root.display()
                );
                eprintln!(
                    "fixture cleanup failed for {}: {error}",
                    self.root.display()
                );
            }
        }
    }

    fn key_file(root: &Path, name: &str, key: &SecretKey) -> PathBuf {
        let path = root.join(name);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .unwrap();
        writeln!(file, "{}", hex::encode(key.to_bytes())).unwrap();
        path
    }

    fn digest(path: &Path) -> String {
        let mut file = File::open(path).unwrap();
        let mut hash = Sha256::new();
        let mut buffer = [0u8; 65536];
        loop {
            let count = file.read(&mut buffer).unwrap();
            if count == 0 {
                break;
            }
            hash.update(&buffer[..count]);
        }
        hex::encode(hash.finalize())
    }

    pub fn run() {
        let cmn = fs::canonicalize(
            std::env::var_os("COMMONS_APP_CMN_BIN")
                .expect("COMMONS_APP_CMN_BIN must name the reviewed prebuilt cmn"),
        )
        .expect("COMMONS_APP_CMN_BIN must exist");
        assert!(cmn.is_file());
        let mut fixture = Fixture::new();
        let version = fixture.command(&cmn, &["--version"], 0);
        assert!(version.contains("0.9.49"));
        assert!(
            version.contains(&format!("({NODE_COMMIT})")),
            "wrong node build: {version}"
        );
        let data = fixture.data.to_str().unwrap().to_owned();
        fixture.command(
            &cmn,
            &[
                "--data-dir",
                &data,
                "init",
                "--yes",
                "--profile",
                "dev",
                "--keystore-mode",
                "file",
                "--relay",
                "off",
                "--register=false",
                "--findable=false",
            ],
            0,
        );
        let address = UdpSocket::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        for (name, value) in [
            ("network.bind_addr", address.to_string()),
            ("discovery.mdns", "false".into()),
            ("discovery.dns", "false".into()),
            ("discovery.pkarr_publish", "false".into()),
            ("discovery.pkarr_resolver", "false".into()),
        ] {
            fixture.command(
                &cmn,
                &["--data-dir", &data, "config", "set", name, &value],
                0,
            );
        }
        let node_log = File::create(fixture.root.join("node.log")).unwrap();
        fixture.node = Some(Process(
            Command::new(&cmn)
                .args(["--data-dir", &data, "node", "start", "--foreground"])
                .current_dir(&fixture.root)
                .env("HOME", &fixture.root)
                .stdin(Stdio::null())
                .stdout(node_log.try_clone().unwrap())
                .stderr(node_log)
                .spawn()
                .expect("start fixture node"),
        ));
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        let info = loop {
            assert!(
                fixture
                    .node
                    .as_mut()
                    .unwrap()
                    .0
                    .try_wait()
                    .unwrap()
                    .is_none(),
                "node exited during startup"
            );
            let result = runtime.block_on(async {
                tokio::time::timeout(
                    Duration::from_secs(2),
                    local_admin_call(&fixture.data, "admin_nodeInfo", json!([])),
                )
                .await
            });
            if let Ok(Ok(info)) = result {
                break info;
            }
            assert!(Instant::now() < deadline, "node did not become ready");
            thread::sleep(Duration::from_millis(200));
        };
        let original =
            EndpointTicket::from_str(info["ticket"].as_str().expect("local node ticket")).unwrap();
        let node_id = original.endpoint_addr().id;
        assert_eq!(info["nodeId"], node_id.to_z32());
        let ticket =
            EndpointTicket::new(EndpointAddr::new(node_id).with_ip_addr(address)).to_string();
        let admin = SecretKey::generate();
        let key = key_file(&fixture.root, "admin.hex", &admin);
        let key = key.to_str().unwrap();
        fixture.command(
            &cmn,
            &[
                "--data-dir",
                &data,
                "admins",
                "add",
                &admin.public().to_string(),
                "--label",
                "T320.112 disposable probe",
            ],
            0,
        );
        let dataset = fixture.local(&runtime, "dataset_create", json!([{}]));
        let namespace = dataset["namespace"].as_str().unwrap();
        let plugin = fixture.local(
            &runtime,
            "plugin_create",
            json!([{"title": "CLI live fixture"}]),
        );
        let plugin_id = plugin["namespace"].as_str().unwrap();
        let mut checks = Vec::new();
        let version = fixture.cmns(&["version"]);
        assert_eq!(version["cmns"], "0.9.49");
        assert_eq!(version["client_rev"], "1d15d69");
        checks.push("version");
        let identity = fixture.cmns(&["whoami", "--key", key]);
        assert_eq!(identity["hex"], admin.public().to_string());
        assert_eq!(identity["endpoint_id"], admin.public().to_z32());
        checks.push("whoami");
        let connection = ["--ticket", &ticket, "--key", key, "--timeout", "15"];
        let status = fixture.cmns(&[&["node", "status"][..], &connection].concat());
        assert_eq!(status["nodeId"], node_id.to_z32());
        assert_eq!(status["version"], "0.9.49");
        assert!(status["grantTicketDirectAddresses"].is_boolean());
        checks.push("node status");
        let human = fixture.command(
            Path::new(env!("CARGO_BIN_EXE_cmns")),
            &[&["--human", "node", "status"][..], &connection].concat(),
            0,
        );
        assert!(human.contains(&format!("nodeId: {}", node_id.to_z32())));
        assert!(human.contains("grantTicketDirectAddresses:"));
        checks.push("node status human");
        let api = fixture.cmns(&[&["api", "status"][..], &connection].concat());
        assert_eq!(api["connected"], false);
        assert!(api["configured"].is_boolean());
        checks.push("api status without sidecar");
        let listed = fixture.cmns(&[&["dataset", "list"][..], &connection].concat());
        assert_eq!(listed, fixture.local(&runtime, "dataset_list", json!([{}])));
        assert!(listed["datasets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["namespace"] == namespace));
        checks.push("dataset list");
        let page =
            fixture.cmns(&[&["dataset", "list", "--cursor", namespace][..], &connection].concat());
        assert_eq!(
            page,
            fixture.local(&runtime, "dataset_list", json!([{"cursor": namespace}]))
        );
        checks.push("dataset list cursor");
        let expected = fixture.local(&runtime, "dataset_show", json!([{"namespace": namespace}]));
        assert_eq!(
            fixture.cmns(&[&["dataset", "show", namespace][..], &connection].concat()),
            expected
        );
        checks.push("dataset show");
        let caps = fixture.cmns(&["cap", "--data-dir", &data, "list"]);
        assert_eq!(caps["datasets"], listed["datasets"]);
        assert!(caps["plugins"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["namespace"] == plugin_id));
        checks.push("cap list");
        let caps_page = fixture.cmns(&["cap", "--data-dir", &data, "list", "--cursor", namespace]);
        assert_eq!(caps_page["datasets"], page["datasets"]);
        assert_eq!(caps_page["cursor"], page["cursor"]);
        checks.push("cap list cursor");
        assert_eq!(
            fixture.cmns(&["cap", "--data-dir", &data, "show", namespace]),
            expected
        );
        checks.push("cap show dataset");
        assert_eq!(
            fixture.cmns(&["cap", "--data-dir", &data, "show", plugin_id]),
            fixture.local(&runtime, "plugin_show", json!([{"namespace": plugin_id}]))
        );
        checks.push("cap show plugin");
        let invalid =
            fixture.refused(&[&["dataset", "show", "invalid-namespace"][..], &connection].concat());
        assert!(invalid.contains("the node refused the call"));
        checks.push("dataset show invalid namespace");
        let outsider = key_file(&fixture.root, "outsider.hex", &SecretKey::generate());
        let refused = fixture.refused(&[
            "node",
            "status",
            "--ticket",
            &ticket,
            "--key",
            outsider.to_str().unwrap(),
            "--timeout",
            "15",
        ]);
        assert!(refused.contains("the node refused this key"));
        checks.push("node status unenrolled key");
        let absent = fixture.refused(&["sidecar", "--node-data-dir", &data, "status"]);
        assert!(absent.contains("Start the sidecar with"));
        checks.push("sidecar status absent");
        drop(fixture.node.take());
        let stopped = fixture.refused(&["cap", "--data-dir", &data, "list"]);
        assert!(stopped.contains("admin.sock"));
        checks.push("cap list stopped node");
        assert_eq!(checks, EXPECTED_CHECKS);
        println!(
            "{}",
            json!({
                "gate": "real_node_cli_interoperability", "passed": true,
                "checks": checks, "check_count": EXPECTED_CHECKS.len(),
                "node_commit": NODE_COMMIT, "node_sha256": digest(&cmn),
                "cmns_sha256": digest(Path::new(env!("CARGO_BIN_EXE_cmns"))),
                "cmns_version": version, "node_id": node_id.to_z32(),
                "route": "explicit loopback signed control and same-user local admin socket",
                "control_address": address.to_string(),
            })
        );
    }
}
