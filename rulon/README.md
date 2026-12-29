# rulon

Home automation application for the WAGO PFC200. This first version shows the
live state of all digital channels in a web panel, a JSON API and an MCP
server. It controls lights and covers, such as blinds, with push buttons and from
Home Assistant, and switches, such as heating circuits, from Home Assistant.
Other channels work over MQTT like in the old bridge.

Rulon replaces [kbus_mqtt_bridge](../kbus_mqtt_bridge/). Only one process can use
K-Bus, so the two cannot run on a controller at the same time. At startup Rulon
turns off all outputs except [lights that were on](#lights-after-a-restart).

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

The host build simulates K-Bus with 12 input and 12 output modules. Choose
a module in the panel to see its channels and click an input to change it. With
the example [devices](devices.toml), input 13 on module 2 is the push button of
a light. Inputs 16 and 17 on module 3 open and close a blind.
Editing devices in the panel overwrites this example file.

```bash
(cd rulon && cargo run)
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

## Installing on the PFC200

Rulon lives in `/opt/rulon` and runs as root. The script
[S99_rulon](scripts/S99_rulon) starts it at boot and again 3 seconds after it
ends.

Copy the [example](config.toml) to `config.pfc200.toml`, which Git ignores,
because it will contain the password:

```bash
cp -n rulon/config.toml rulon/config.pfc200.toml
```

Edit the copy and send it with the program. Nothing starts yet:

```bash
task rulon:deploy
scp rulon/config.pfc200.toml admin@pfc200:config.toml
```

On the controller, become root with `su` and put the files in place:

```sh
mkdir -p /opt/rulon
cd /home/admin
mv rulon S99_rulon config.toml /opt/rulon/
cd /opt/rulon
chown root:root . rulon S99_rulon config.toml
chmod 700 . rulon S99_rulon
chmod 600 config.toml
```

Then replace the bridge. All outputs turn off until Rulon has started and
received the retained messages. The files of the bridge stay in
`/opt/kbus_mqtt_bridge`.

```sh
/etc/rc.d/S99_kbus_mqtt_bridge stop
rm /etc/rc.d/S99_kbus_mqtt_bridge
ln -s /opt/rulon/S99_rulon /etc/rc.d/S99_rulon
/etc/rc.d/S99_rulon start
```

To run the bridge again:

```sh
/etc/rc.d/S99_rulon stop
rm /etc/rc.d/S99_rulon
ln -s /opt/kbus_mqtt_bridge/S99_kbus_mqtt_bridge /etc/rc.d/S99_kbus_mqtt_bridge
/etc/rc.d/S99_kbus_mqtt_bridge start
```

To update Rulon, run `task rulon:deploy`, put `rulon` and `S99_rulon` in place
as above and run `/etc/rc.d/S99_rulon restart`.

The log is in `/var/log/rulon.log`. The log of the previous run is in
`/var/log/rulon.log.1`. Only root can read them.

## Configuration

Pass a TOML file with `rulon --config config.toml`. See the
[example](config.toml). Without a file the server listens on
port 8080 of all IPv4 interfaces.

### Devices

Devices are in a separate file, by default `devices.toml` in the working
directory. Set another path with `devices` in the configuration. Without the
file there are no devices. See the [example](devices.toml).

Add, edit and delete devices in the panel, through the API or with MCP. Rulon
checks a change, saves the whole file and applies it without a restart. Other
devices keep working. An output that no device uses anymore is turned off. The
user running Rulon needs write access to the directory of the file.

Rulon generates this file, so do not edit it by hand.

The same rules apply to the file and to changes. Two devices cannot have the same
output, two devices of one class cannot have the same `id`, the channels must
exist and names cannot be empty. An `id`
consists of lowercase letters `a-z`, digits and single underscores between
them, like an entity ID in Home Assistant. Several devices may share an input.
Rulon refuses to start with an invalid file.

A light with an `input` toggles when the push button on it is pressed. Holding
and releasing the button has no effect, and neither has a button that is held
during startup.

Set `enabled` to `false` to disable a device for some time, for example during
work on Home Assistant. It turns off and ignores its buttons and all requests,
also after a restart. It keeps its configuration and channels, so the
[legacy MQTT topics](#topics-of-the-old-bridge) do not control them. After it is
enabled again, it starts turned off. This does not replace cutting the
power during work in the cabinet.

Write in `note` anything worth remembering about the device, such as the type of
its bulbs or the number of its cable. The panel shows it when the device is
edited. It is not sent to Home Assistant.

### Switches

A switch controls one output, for example a heating circuit. Without additional
settings it only turns on and off on request. Three optional times in minutes
turn it off without any request. Each may have up to 1380 minutes, which is 23
hours. Rulon measures them by itself, so they work also without Home Assistant
and the broker.

- `request_valid_minutes`: a request to turn on is valid for this time. Each new
  one starts the time again, and without it the switch turns off. Set it when
  whatever controls the switch regularly repeats its requests. It must do it
  clearly more often, for example a thermostat every 5 minutes with 15 minutes
  here. Otherwise the relay switches needlessly and `max_on_minutes` starts from
  the beginning each time.
- `max_on_minutes`: the longest time on, counted from the moment when the switch
  turned on. New requests do not extend it. Set it for a device that must not
  work for too long without a break.
- `pause_minutes`: how long the switch stays off after `max_on_minutes`. It
  rejects requests to turn on during that time and needs a new one later. The
  two times must be set together.

The times are the same for requests from every source. Turning the switch off by
hand starts no pause, and turning it on again starts the longest time from the
beginning.

A person can turn the switch on during its pause. The panel asks for
a confirmation, and the API and MCP need `override_pause` in the request. The
longest time then starts from the beginning, with the next pause after it.

A change of the configuration does not start the times again, as long as the
switch stays on the same output. New times apply at once. A new switch always
starts turned off, also on an output that was on. After a restart all switches
are off and wait for a new request, also if they were paused.

There are two exceptions. Disabling a switch ends its times and its pause. In an
uploaded [device file](#backup), a switch on the output of another switch takes
over its state and times.

### Covers

A cover is a blind, a shutter or a curtain with a drive that has separate power
for each direction. It moves only while it has power, and its own limit switches
stop it at both ends. One output opens the cover and another one closes it. For
a blind or a shutter opening means up.

Rulon never turns on both outputs of a cover, but it does not replace the
protection of the drive. The interlock of the relays in the cabinet and the limit
switches of the drive must work without Rulon.

All times depend on the drive, so Rulon has no default values and checks only
that they make sense. Take them from the documentation of the drive and from
measurements:

- `travel_open_seconds` and `travel_close_seconds`: the whole way from one end to
  the other, with the turn of the slats.
- `travel_margin_seconds`: how much longer the output stays on, so that the cover
  reaches the end. It may be 0.
- `direction_pause_ms`: the pause with both outputs off before a change of the
  direction. A new or changed cover and every cover after a restart also waits
  this long before its first movement.
- `tilt_open_seconds` and `tilt_close_seconds`: the turn of the slats at the
  beginning of a movement. They are optional and must be set together. Rulon only
  saves them for now.

A request to open or close moves the cover the whole way. A request for the
opposite direction stops the cover, waits for the pause and moves it back.
Repeating the same request does not extend the movement. Rulon does not know the
position yet, so a request to open a cover that is already open turns on the
output for the whole time.

Two momentary push buttons are optional. Set `input_open`, `input_close` and
`hold_ms` together. The buttons work without Home Assistant and the broker:

- A press shorter than `hold_ms` moves the cover the whole way. A longer one
  moves it only until the release. With 0 every release stops the cover.
- Any press during a movement only stops the cover, also when the movement was
  requested from somewhere else. The same press never starts it again. A press
  during the pause cancels the movement that waits for it.
- Pressing both buttons stops the cover. Until both are released, it also rejects
  requests to open or close, but accepts a request to stop.
- A button held during startup or a change of the configuration does nothing
  until it is pressed again.

Every change of the configuration of a cover stops it, also a new name. Changes
of other devices do not. After a restart covers do not move until a new request.

### Backup

Rulon does not keep older versions of its configuration. After changing the
devices, download `devices.toml` in **Settings** in the panel. To restore them,
upload the file there. On a new controller
[install Rulon](#installing-on-the-pfc200) first.

The uploaded file replaces all devices without a restart. Devices that are not in
it are deleted, also from Home Assistant. A device with another ID than now
is a [new one](#changing-the-id-of-a-device) for Home Assistant. An invalid file
changes nothing.

The panel does not offer `config.toml`, because it has the password. Keep the
`config.pfc200.toml` from the installation.

### Lights after a restart

A light returns to its previous state after a restart, a failure or a power cut.
Set `max_outage_minutes` to keep it off after a longer outage, for example when
nobody waits for the light anymore. With 0 the light always starts turned off.

Rulon saves the state of outputs in `state.toml` in the working directory. Set
another path with `state` in the configuration. It writes the file when an output
changes and when it stops. While a light with a limit is on, it also writes the
file every 10 minutes, so after a power cut the outage may seem up to 10 minutes
longer than it was.

If the clock went back during the outage, its length is unknown and lights with
a limit stay off. Without the file, or if it is damaged, all lights start turned
off. Switches are off until a new request, and outputs that no device uses until
the broker sends their retained messages.

### Logging

`RUST_LOG` sets the log level. The default is `info`.

## MQTT

Add the `[mqtt]` section to the configuration to connect to a broker. See the
[example](config.toml). It requires `id` in the `[controller]` section, the name
of the controller at the broker. The broker must support MQTT 5, like Mosquitto
since version 1.6.

Rulon notices at once that the broker has closed the connection. If the broker
disappears from the network, it takes up to a minute. Rulon then tries to
connect every few seconds.

The password is hidden when Rulon logs its configuration. Let only the user
running Rulon read the file.

For development, use the simulated K-Bus with the separate broker and Home
Assistant from [ha-test](../ha-test/). Do not connect it to the broker of the
house.

### Devices in Home Assistant

Home Assistant finds each light, switch and cover by itself through MQTT Discovery,
with the default prefix `homeassistant`. A light with the ID `office_main` becomes
a device with the entity `light.office_main`, and a switch with the ID
`office_heating` has the entity `switch.office_heating`. A cover with the ID
`office_window` has the entity `cover.office_window`. Changes in the panel need
no restart.

With `rulon` as the `id` of the controller, the light has the topics below.
A switch has the same ones with `switch` instead of `light`:

| Topic | Message | Retained |
| --- | --- | --- |
| `rulon/status` | `online` or `offline`, for the whole controller | yes |
| `rulon/light/office_main/state` | `ON` or `OFF` | yes |
| `rulon/light/office_main/availability` | `online`, or `offline` if the device is disabled | yes |
| `rulon/light/office_main/set` | Command `ON` or `OFF` | ignored |
| `rulon/light/office_main/power` | Power in watts, only if it is configured | yes |
| `homeassistant/device/rulon_light_office_main/config` | Description for Home Assistant | yes |

A cover has the same topics with `cover` instead of `light`, but other messages
and no power:

| Topic | Message | Retained |
| --- | --- | --- |
| `rulon/cover/office_window/state` | `opening`, `closing`, or `None` if the cover does not move | yes |
| `rulon/cover/office_window/set` | Command `OPEN`, `CLOSE` or `STOP` | ignored |

- A disabled device is unavailable. A deleted one disappears, also if it was
  deleted without a connection to the broker. If Home Assistant was off at that
  time, the device stays there without a state. Delete it by hand.
- A new name does not create a new entity. Home Assistant uses the area only for
  a device that has none, so change it there as well.
- A new ID creates a new device with new entities. To keep the history, see
  [changing the ID](#changing-the-id-of-a-device).
- A device deleted in Home Assistant returns when Home Assistant or Rulon
  connects to the broker again. Delete the device in Rulon instead.
- Home Assistant does not know about the pause of a switch and cannot override
  it. A command to turn on has no effect then, and Rulon logs a warning.
- The state of a cover that does not move is unknown, because Rulon does not
  know its position yet. Both directions stay available in Home Assistant. Set
  the kind of the cover, such as a blind or a curtain, in the settings of the
  entity.
- A command to open or close has no effect while the push buttons block the
  cover, and Rulon logs a warning.
- For a thermostat, set `max_cycle_duration` to at most `max_on_minutes` and
  `cycle_cooldown` to at least `pause_minutes`. The thermostat then controls the
  cycles, and the limit in Rulon is only a backup. The same times work as well,
  because Rulon waits a quarter of a second longer.

#### Power and energy

Set `power_watts` to the power that the device takes when it is on. For several
equal bulbs set the power of one and their number in `power_multiplier`. It may
have a fraction, for example for an LED strip with the power given per meter.

The device in Home Assistant then also has a sensor, such as
`sensor.light_office_main_power` or `sensor.switch_office_heating_power`. It
shows the total power while the device is on and 0 while it is off. Rulon does
not measure anything.

Home Assistant calculates the energy. In **Settings > Dashboards > Energy** add
an individual device and choose only its power sensor. Home Assistant 2026.11 and
later then offers to create the energy sensor. In an older version create the
**Integral** helper with the prefix `k`, the time unit hours, the method *left*
and the maximum sub-interval of 5 minutes, and choose it as the energy sensor.

The total is in Home Assistant, so a restart of Rulon does not reset it. Energy
is not counted while Home Assistant or the connection does not work. If the
connection ends while the device is on, the energy of up to 5 minutes before
that is lost too.

#### Changing the ID of a device

To keep the history and the energy total, change the ID in this order:

1. In Home Assistant change the entity IDs of the device, its power sensor and
   its energy sensor to the new ones.
2. Change the ID in Rulon while it is connected to the broker. Otherwise the new
   device may appear before the old one is removed, and its entity ID gets `_2`
   at the end.
3. In **Settings > Dashboards > Energy** choose the sensors with the new IDs.

Choose an ID that has no data in Home Assistant, for example from a deleted
device. Otherwise the history stays under the old ID.

If you change the ID only in Rulon, the energy sensor stops counting without any
warning. Change the ID back and it counts again. The new ID then already has
data in Home Assistant, so start again with another one.

It becomes a new device in Home Assistant, with the name and area from
Rulon. Set your own name, area and labels of the device again.

### Topics of the old bridge

Rulon serves the topics of `kbus_mqtt_bridge`, so the existing automation keeps
working. `legacy_prefix` is the beginning of the topics. The bridge built it from
its device name and the MAC address of the controller.

| Topic after the prefix | Purpose |
| --- | --- |
| `/input/{number}` | Rulon publishes `true` or `false` when an input changes, with QoS 1 and without retain |
| `/output/{number}` | Rulon sets the output. It accepts `true`, `on`, `ON` or the byte `0x01`, and `false`, `off`, `OFF` or the byte `0x00` |

These topics work only for channels that no device uses. Rulon does not publish
an input of a device and ignores messages for its output, also retained ones. An
input changed in the panel, API or MCP is published like a change of its switch.
The broker skips messages over 10 KiB for Rulon, so they do not appear in the
log.

After a device is deleted or moved to another output, these topics control its
previous output again. The output is turned off, but if the broker has an old
retained message for it, the output may turn on at the next connection. Remove
that message from the broker or send a new one.

After connecting, Rulon publishes `true` for each active input, and retained
messages set the outputs. When the connection is lost, Rulon turns off all
outputs that no device uses, because nothing else can control them. Lights,
switches and covers keep working without the broker, and a moving cover does not
stop. Changes of inputs from that time are not published later.

The bridge also has the topics `status` and `heartbeat`. Rulon does not.

## Panel languages

The panel uses the first language of the browser that it has, or English. Names
of devices and areas are shown as entered. The API, MCP and logs are in English.

All texts of the panel are in `panel/src/locales`, one JSON file for each
language in the [i18next format]. Do not write texts directly in the code. To
add a language, copy `en.json` to a file named with the language code, such as
`de.json`, translate the values and build the panel. A missing text is shown in
English.

[i18next format]: https://www.i18next.com/misc/json-format

## Panel, API and MCP

The server has no login. Access to it is controlled by the network.

| Address | Purpose |
| --- | --- |
| `/` | Web panel |
| `GET /api/v1/io/modules` | Modules in their order on the rail, with the channels of each one |
| `GET /api/v1/io/input` | State of all inputs, `[0,1,0,...]` |
| `GET /api/v1/io/input/{number}` | State of an input, `0` or `1` |
| `PUT /api/v1/io/input/{number}` | Changes an input, body `0` or `1` |
| `GET /api/v1/io/output` | Requested state of all outputs |
| `GET /api/v1/io/output/{number}` | Requested state of an output |
| `GET /api/v1/lights` | Configuration and state of all lights |
| `POST /api/v1/lights` | Adds a light, body as in the example below |
| `PUT /api/v1/lights/{id}` | Turns a light on or off, body `{"on": true}` |
| `PUT /api/v1/lights/{id}/config` | Replaces the configuration of a light, which may change its `id` |
| `DELETE /api/v1/lights/{id}` | Deletes a light |
| `GET /api/v1/switches` | Configuration and state of all switches |
| `POST /api/v1/switches` | Adds a switch |
| `PUT /api/v1/switches/{id}` | Turns a switch on or off, body `{"on": true}`, or `{"on": true, "override_pause": true}` during its pause |
| `PUT /api/v1/switches/{id}/config` | Replaces the configuration of a switch |
| `DELETE /api/v1/switches/{id}` | Deletes a switch |
| `GET /api/v1/covers` | Configuration and state of all covers |
| `POST /api/v1/covers` | Adds a cover |
| `PUT /api/v1/covers/{id}` | Moves or stops a cover, body `{"action": "open"}`, `"close"` or `"stop"` |
| `PUT /api/v1/covers/{id}/config` | Replaces the configuration of a cover and stops it |
| `DELETE /api/v1/covers/{id}` | Deletes a cover |
| `GET /api/v1/devices.toml` | Device file with the configuration of all devices |
| `PUT /api/v1/devices.toml` | Replaces all devices with those from the file in the body |
| `GET /api/v1/events` | Server-sent events `modules`, `input`, `output`, `lights`, `switches` and `covers`, each with the full state after changes |
| `/mcp` | MCP server (Streamable HTTP) |

The MCP server has the same operations, except for the event stream.
`list_lights` and `set_light` control the lights. `add_light`, `update_light`
and `delete_light` change their configuration. `list_switches`, `set_switch`,
`add_switch`, `update_switch` and `delete_switch` do the same with switches, and
`list_covers`, `control_cover`, `add_cover`, `update_cover` and `delete_cover`
with covers.
`get_device_file` and `replace_device_file` read and replace the whole device
file. `list_io_modules`, `list_io_inputs`, `get_io_input`, `set_io_input`,
`list_io_outputs` and `get_io_output` give access to raw I/O.

The configuration of a light has the same fields as the device file. `area`,
`input`, `max_outage_minutes`, `power_watts`, `power_multiplier` and `note` are
optional:

```json
{"id": "office_main", "name": "Main", "area": "Office", "enabled": true, "output": 50, "input": 13, "max_outage_minutes": 60, "power_watts": 12, "power_multiplier": 6, "note": "GU10, 3000 K"}
```

A switch has the optional fields `area`, `request_valid_minutes`,
`max_on_minutes`, `pause_minutes`, `power_watts`, `power_multiplier` and `note`:

```json
{"id": "office_heating", "name": "Heating", "area": "Office", "enabled": true, "output": 12, "request_valid_minutes": 15, "max_on_minutes": 30, "pause_minutes": 15, "power_watts": 1010}
```

Its state also has `turns_off`, with the time and the reason (`request_expired`
or `limit`), and `paused_until`. They are null when they do not apply. Times are
in seconds since the start of 1970, UTC:

```json
{"on": true, "turns_off": {"at": 1798375800, "reason": "limit"}, "paused_until": null}
```

A cover has the optional fields `area`, `tilt_open_seconds`,
`tilt_close_seconds`, `input_open`, `input_close`, `hold_ms` and `note`. The
times here are only an example:

```json
{"id": "office_window", "name": "Window", "area": "Office", "enabled": true, "output_open": 20, "output_close": 21, "travel_open_seconds": 42.5, "travel_close_seconds": 41, "travel_margin_seconds": 3, "direction_pause_ms": 800, "tilt_open_seconds": 1.5, "tilt_close_seconds": 1.5, "input_open": 16, "input_close": 17, "hold_ms": 400}
```

Its state also has `motion`, which is `opening`, `closing` or `stopped`. It is
`stopped` also during the pause before a movement.

A change replaces the whole configuration, so an optional field that is missing
in the request loses its value.

An invalid setting gives status 422 and the reason. `code` is `invalid`,
`missing` for a channel that does not exist, or `taken`:

```json
{"field": "output", "code": "taken", "message": "light \"desk\": output 50 belongs to light \"office_main\""}
```

A device file with a syntax error or an unknown field gives status 422 and the
reason as text.

A request to control a disabled device gives status 409. So does a request to
open or close a cover blocked by its push buttons, and a request to turn on
a switch during its pause without `override_pause`. Use this field only for
a deliberate decision of a person, not in an automation.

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
