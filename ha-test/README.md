# ha-test

Home Assistant and Mosquitto for testing Rulon without the house. They run in
containers that cannot reach other networks, and their ports are open only on
`localhost`.

You need `docker compose` and [Task](https://taskfile.dev). The environment has
been tested only with Podman and its `docker` command, which needs the API
socket:

```bash
systemctl --user enable --now podman.socket
```

Start the environment from the workspace root:

```bash
task ha-test:reset
```

This deletes the previous test environment with its data and starts a new one,
always in the same state. It takes about 10 seconds. The first run also downloads
the images, almost 3 GB. To only delete the environment, run
`task ha-test:down`.

| Service | Address | Login |
| --- | --- | --- |
| Home Assistant | <http://127.0.0.1:18123> | `test`, password `test` |
| Mosquitto | `127.0.0.1:18830` | none |

Rulon runs on the host, so nothing stops it from connecting to the broker of the
house. Use a separate configuration with the address above:

```toml
[controller]
id = "rulon_test"

[mqtt]
host = "127.0.0.1"
port = 18830
legacy_prefix = "pfc200/00:30:de:48:18:71"
```

## Contents

[config](config/) has the main lights of the office and the living room, defined
in YAML as in the house, with the power and energy of the office light. The
Energy dashboard shows that light. Node-RED and the mapping of topics in
Mosquitto are not included. A test publishes the messages of the old automation
itself.

[setup.py](setup.py) creates the user and connects Home Assistant to the broker.
It writes an access token to `/config/token` in the container for scripts that
use the API.

Before Home Assistant in the house is updated, change its version in
[compose.yaml](compose.yaml) and repeat the tests.
