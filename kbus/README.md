# kbus

## Overview

`kbus` is a Rust library that provides a high-level interface for interacting
with the K-Bus on WAGO devices. It is built on top of `kbus-sys`, which provides
low-level FFI bindings to the WAGO Device Abstraction Layer (DAL). The library
allows for reading and writing process data, managing device states, and
triggering bus cycles.

## Hardware

The default `hardware` feature provides `KBus::new()`. Opening the device
queries WAGO's K-Bus information service for module types, channel counts
and bit ranges. Each open starts with a zeroed local process image.
Stage desired outputs with `bus.outputs_mut()` or `bus.module_mut(index)`.
Call `bus.trigger_bus_cycle()` to transfer outputs and sample inputs, then
read the snapshot with `bus.inputs()` or `bus.module(index)`.

The first cycle writes the entire output image, including any values staged
before that cycle. Subsequent cycles skip unchanged writes and still run
Push. A state change or a failed write or Push forces a full write on the
next explicit cycle. A read failure can occur after outputs have already
been transferred. On any failure the previous input snapshot remains
available. The caller decides whether to continue.

The bindings are pregenerated. Building for hardware requires the WAGO
SDK libraries for linking. The controller must provide the corresponding
runtime libraries.

For reference, the source repositories are:

- [WAGO PFC Firmware SDK](https://github.com/WAGO/pfc-firmware-sdk-G2)
- [WAGO PFC HowTos](https://github.com/WAGO/pfc-howtos)
  - [Building Rust Executables](https://github.com/WAGO/pfc-howtos/tree/master/HowTo_BuildRustExecutables)

## Optional simulation

The `simulated` feature provides `KBus::simulated(rail)` and `Controller`.
Enable it alongside `hardware` or on its own. At least one feature is required.

Each simulation has its own bus and controller. The controller replaces the
global input and output helpers from `kbus-mock`. Each bus cycle transfers
the requested outputs and samples the controller's inputs. Use
`bus.on_cycle(...)` to observe each completed cycle, including short pulses.

From the workspace root, test simulation on the host with
`cargo test -p kbus --no-default-features --features simulated`.
To cross-compile the tests with both backends, run
`source env-kbus.sh && cargo test -p kbus --all-features --no-run`.

## License

This project is licensed under the MIT License - see the [LICENSE](LICENSE)
file for details.

## Disclaimer

This is an independent open-source project and is not affiliated with,
endorsed by, or sponsored by WAGO GmbH & Co. KG. All trademarks belong
to their respective owners.

This library interacts with proprietary WAGO systems. Ensure compliance with
all relevant licensing and usage policies when using it in your projects.
