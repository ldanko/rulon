# rulon

Home automation application for the WAGO PFC200. This first version shows the
live state of all digital channels in a web panel, a JSON API and an MCP
server, and lets clients change inputs. It does not control outputs and does
not use MQTT yet.

Rulon will replace [kbus_mqtt_bridge](../kbus_mqtt_bridge/). Only one process
can use K-Bus, so the two cannot run on a controller at the same time.

**Do not run this version on a controller in use.** It takes over K-Bus and
turns all outputs off.

## Development environment

Enter the Nix environment in the workspace root before you work on the project:

```bash
nix develop
```

It provides Node.js for the panel and Playwright with Chromium that runs without
a window. Rust and the WAGO toolchain come from the system. Without Nix, use
your own Node.js 20.19 or 22.12 and newer.

If Nix reports disabled features, add
`experimental-features = nix-command flakes` to `~/.config/nix/nix.conf`.

## Running on the host

The host build simulates K-Bus. Click an input in the panel to change it.

```bash
cargo run -p rulon
(cd panel && npm ci && npm run dev)
```

Run the commands from the workspace root in two terminals and open the address
printed by Vite.

Vite listens only on localhost. To open the panel from another machine, start
it with `npm run dev -- --host` and use the IP address of the host.

### Screenshots without a display

With Rulon running, take a screenshot of the panel:

```bash
playwright screenshot --viewport-size 390,844 --color-scheme dark \
  --wait-for-timeout 1000 http://127.0.0.1:8080/ /tmp/panel.png
```

Scripts can load Playwright with `require("playwright-core")`.

## Release build

```bash
task rulon:build:release      # host
task rulon:build:arm:release  # PFC200 G2 FW32
```

The binary contains the panel. The build fails if the panel has not been
built, which the tasks do for you. See the
[workspace instructions](../README.md) for the hardware toolchain.

## Configuration

Pass a TOML file with `rulon --config config.toml`. See the
[example](config.toml). Without a file the server listens on
port 8080 of all IPv4 interfaces.

`RUST_LOG` sets the log level. The default is `info`.

## Panel, API and MCP

The server has no login. Access to it is controlled by the network.

| Address | Purpose |
| --- | --- |
| `/` | Web panel |
| `GET /api/v1/channels` | State of all channels |
| `GET /api/v1/events` | Server-sent events with the full state after changes |
| `PUT /api/v1/inputs/{number}` | Changes an input, body `{"value": true}` |
| `/mcp` | MCP server (Streamable HTTP), tools `list_channels` and `set_input` |

A client changes an input as if its switch had changed. This works the same on
the PFC200 and on the host. The state stays until the switch changes or a client
sets it again, so it can differ from the switch in the meantime.

The value of an output is the last request sent to the bus. The hardware does
not confirm it.

Clients can use an IP address, `localhost` or a name from `allowed_hosts`. The
server rejects other names and requests from pages of other sites.

If the server fails, for example because the port is in use, Rulon logs an
error and the K-Bus loop keeps running.

## Threads and priorities

The K-Bus loop runs on its own thread named `kbus`. On the PFC200 it uses
`SCHED_FIFO` priority 40, so the process needs the privilege to set it.
Running it as root is sufficient. All other work uses the default policy. Keep
logging, file access and network operations out of the K-Bus thread.

## Disclaimer

This is an independent open-source project and is not affiliated with,
endorsed by, or sponsored by WAGO GmbH & Co. KG. All trademarks belong
to their respective owners.
