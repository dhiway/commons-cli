# Reviewed CLI integration (T320.112)

`cmns` and the reviewed node both declare workspace version `0.9.49` in
their root `Cargo.toml`; `crates/cmns/Cargo.toml` inherits it. The node target
is `3dcb9f535199bb102e7e9ce4b3d4b1e2ac2e93e5`.

The client and test-only auth-wire use HTTPS revision
`1d15d693d992d4c6668f91eddfe9758bb4f3a2f8`. All eight transport patches match
that client's `Cargo.toml` and `transport-pins.toml`. Cargo resolved one source
for each pinned crate, including Origin `2e8b574b1215036cfc12e2273fcdf951e6091356`.
The manifest change and lockfile resolution are separate commits. Resolution
became possible after the coordinator confirmed the owner's publication of
the client branch; the original unpushed-revision blocker is resolved.

The client diff from `2460a97` is additive: plugin operation constants and
sets, the `plugin_bound` and `key_table_full` refusals, and the defaulted
`AdminNodeInfo.grant_ticket_direct_addresses` field. Existing control/local
call signatures and signed exchange behavior are unchanged. The CLI forwards
JSON and already handles arbitrary refusal codes; it constructs no
`AdminNodeInfo` literals. No compatibility code or production source change
is needed. The live gate checks that the new field survives `node status`.

`commons-release-verify` stays at
`b9e955461012e26fb34c25be27cbc70cb0e49727`: Cargo accepted the existing verifier
with the new graph without another package version change. Its release
manifest checks are independent of the client wire changes. Runtime evidence
for its existing update suite is still required on AWS.

## AWS gates

Use stock Rust/Cargo 1.99.0 and `CARGO_BUILD_JOBS=4`. No compilation or live
fixture execution was performed on the Mac. On the exact committed CLI head,
the ordinary builder run is:

```sh
cargo fmt --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --all-targets --no-fail-fast
python3 scripts/check-transport-pins.py Cargo.lock
python3 -B -m unittest discover -s scripts/tests -v
```

For the separate node-binary builder run, request the node repository with
`--node-commit 3dcb9f535199bb102e7e9ce4b3d4b1e2ac2e93e5 --node-bin cmn`.
The builder exports `COMMONS_APP_CMN_BIN`. Its Cargo command is exactly:

```sh
cargo test --locked -p cmns --test live_node -j 4 -- --include-ignored --nocapture --test-threads=1
```

Do not append a test-name filter, `--exact`, `--ignored`, or `--quiet`. The
target contains exactly one ignored parent, `real_node_cli_interoperability`.
It fails when the binary variable is absent, the node identifies another
commit/version, or any command fails its assertions. On non-Unix platforms
the selected test explicitly fails instead of compiling into an empty target.
There are no ignored leaves or nested test binaries. Cargo builds the `cmns`
binary before the parent starts and supplies its path via `CARGO_BIN_EXE_cmns`;
the parent never invokes Cargo.

Keep the builder's raw stdout/stderr and exit status. After this Cargo command
exits zero, validate its individual raw log (not the combined ordinary log):

```sh
python3 scripts/check-live-node-log.py /path/to/node-binary/cargo-1.log
```

This required acceptance check demands exactly one passing test, zero failed,
ignored, measured or filtered tests, and one receipt containing exactly the
16 expected command checks. It rejects skip markers and any nonzero filtered
count. It uses the final summary and receipt, since child output can interrupt
the parent's `test ... ok` line. An empty or accidentally filtered invocation
cannot satisfy it. The JSON receipt includes both binary SHA-256 digests,
the full expected node commit, CLI/client versions, node ID and loopback
address. The enclosing builder manifest identifies the exact CLI source SHA.

## Fixture and coverage

The fixture creates a private temporary directory, initializes a dev node
with relay, registration, findability and discovery disabled, and starts it
in the foreground as the test user. It polls the private local admin socket,
enrolls an ephemeral test-only admin, and seeds one dataset and one plugin
document through local RPC. It derives the node ID from its typed ticket,
then creates a ticket containing only the reserved loopback address. The
production CLI still uses the Commons endpoint profile and signed control
sessions. This proves direct loopback interoperability, not relay routing or
Internet lookup behavior.

Every subprocess has a deadline. All child stdout/stderr is printed without
filtering; the node log is also printed on failure. Drop guards kill/reap the
node and remove its data and ephemeral keys on success or unwinding. An
external SIGKILL of the entire test cannot run those guards; the disposable
AWS instance remains the final cleanup boundary.

| Shipped command | Live coverage |
| --- | --- |
| `version`, `whoami` | CLI/client version and ephemeral caller identity |
| `node status` | Real signed response, identity/version/new field, human output, unenrolled-key refusal |
| `api status` | Real signed response with no sidecar connected |
| `dataset list` | Nonempty seeded dataset and explicit cursor request, compared to local RPC |
| `dataset show` | Seeded dataset equals local RPC; invalid namespace refusal |
| `cap list` | Seeded dataset/plugin and cursor over the local socket; stopped-node error |
| `cap show` | Plugin response and fallback from plugin lookup to dataset lookup |
| `sidecar status` | Absent-sidecar error only; no sidecar binary is supplied by this gate |
| `cap check` | Not live-covered: requires a separate `cmn-http` executable and capability folder |
| `update check`, `update apply`, `node upgrade` | Not live-covered: require signed release fixtures and install/update flows; covered separately by the existing ordinary update suite |

No `mcp` or `identity` command group ships yet. The gate does not invent one.
Successful sidecar operations, a connected HTTP status, pagination beyond
the server's page size, remote/relay routing, release installation and
graceful node recovery remain outside this fixture's evidence.

The sole ignored or runtime-environment-gated Rust test is
`real_node_cli_interoperability`, requiring `COMMONS_APP_CMN_BIN` only when
explicitly included. Existing `sidecar` and `update` integration targets use
Unix compile-time guards; they have no runtime skip branch.
