# RULON

Rust Local Orchestration of Nodes

This workspace contains the Rulon application, the older MQTT bridge that it
will replace, and their K-Bus libraries. The packages keep their own versions
and share one Cargo.lock.

| Package | Purpose |
| --- | --- |
| [rulon](rulon/) | Home automation application with a web panel, API, MCP server and MQTT |
| [panel](panel/) | Web panel embedded in Rulon |
| [kbus_mqtt_bridge](kbus_mqtt_bridge/) | Legacy MQTT bridge and its configuration and startup script |
| [kbus](kbus/) | High-level K-Bus interface for the selected target |
| [kbus-sys](kbus-sys/) | WAGO DAL bindings for hardware builds |
| [ha-test](ha-test/) | Home Assistant and an MQTT broker for tests |

## Host

Run these commands from the workspace root with Rust 1.100 or newer on Linux.
The default workspace member is the bridge. Add `-p rulon` to build Rulon. The
host build uses simulation and requires no firmware SDK.

```bash
cargo build
cargo build --release
task test
```

The bridge selects the `simulated` feature of `kbus` on the host. The
library itself defaults to `hardware`. To test all host packages, run
`cargo test --workspace --exclude kbus-sys --no-default-features --features kbus/simulated,mock-kbus`.

The host build simulates only K-Bus. Running the bridge still uses real MQTT.
Use an isolated broker for testing.

## PFC200 G2 FW32

1. Install the Rust target with `rustup target add armv7-unknown-linux-gnueabihf`.
2. Extract the WAGO YBP 03.00.05 toolchain under
   `/opt/ybp-glibc-x86_64-wago-toolchain-03.00.05`.
3. Build the matching G2 firmware SDK in `../pfc-firmware-sdk-G2`. The bridge
   links against DAL from `ptxproj/platform-wago-pfcXXX` in that checkout.
4. In Bash, select the hardware environment and build the bridge.

```bash
source env-kbus.sh && cargo build --locked --release
```

The script selects the ARM target and sets `--cfg kbus_hardware` in its
target-specific flags. It rejects global `RUSTFLAGS` or
`CARGO_ENCODED_RUSTFLAGS` because those take precedence. An ARM target
alone does not select hardware. The old `devenv.sh` name remains an alias.
Use a fresh shell for host builds or run the Task commands below.

The release binary is
`target/armv7-unknown-linux-gnueabihf/release/kbus_mqtt_bridge`.
The bridge features `real-kbus` and `mock-kbus` check that the selected
backend matches the request. They do not change the target.

## Task shortcuts

The ARM tasks source the script in a child shell. Host tasks clear the
target selection for the duration of the command.

| Command | Result |
| --- | --- |
| `task build` | Host debug build |
| `task build:release` | Host release build |
| `task build:arm` | Hardware debug build |
| `task build:arm:release` | Hardware release build |
| `task rulon:build:release` | Rulon host release build with the web panel |
| `task rulon:build:arm:release` | Rulon hardware release build with the web panel |
| `task rulon:deploy` | Build Rulon and copy it to the admin home directory of the controller without starting it |
| `task ha-test:reset` | Start a new test Home Assistant and broker |
| `task check` | Check the format, run Clippy and the host tests |
| `task clippy` | Run Clippy on the host packages and fail on warnings |
| `task test` | Host library and application tests with simulation |
| `task fmt` | Format all packages with installed nightly rustfmt |
| `task deploy` | Build and copy the ARM release to the admin home directory without restarting the bridge |

## Disclaimer

This is an independent open-source project and is not affiliated with,
endorsed by, or sponsored by WAGO GmbH & Co. KG. All trademarks belong
to their respective owners.
