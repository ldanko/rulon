# kbus

## Overview

`kbus` is a Rust library that provides a high-level interface for interacting
with the K-Bus on WAGO devices. It is built on top of `kbus-sys`, which provides
low-level FFI bindings to the WAGO Device Abstraction Layer (DAL). The library
allows for reading and writing process data, managing device states, and
triggering bus cycles.

## Features

- Safe Rust wrapper around the WAGO DAL.
- High-level API for K-Bus interaction.
- Support for reading and writing process data.

## Backend selection

Enable at least one Cargo feature. Both may be enabled in the same binary.

- `hardware` (default) provides `KBus::new()` and requires the WAGO SDK.
  Use the DAL reader and writer sessions for physical I/O. Hardware rail
  discovery is pending, so the local image on this path is empty.
- `simulated` provides `KBus::simulated(rail)` and `Controller`. For a host
  without the SDK, disable default features and select only `simulated`.

Each simulation has its own bus and controller. The controller replaces the
global input and output helpers from `kbus-mock`. Each bus cycle transfers
the requested outputs and samples the controller's inputs. Use
`bus.on_cycle(...)` to observe each completed cycle, including short pulses.

From the workspace root, test simulation on the host with
`cargo test -p kbus --no-default-features --features simulated`.
To cross-compile the tests with both backends, run
`source env-kbus.sh && cargo test -p kbus --all-features --no-run`.

## Hardware requirements

To use this library, you need WAGO PFC firmware SDK and associated libraries for both build time (linking) and runtime use.
The bindings are pregenerated, so you don't need to regenerate them or have the headers
available during build time, but the DAL libraries themselves are required during compilation for linking.

For reference, the source repositories are:

- [WAGO PFC Firmware SDK](https://github.com/WAGO/pfc-firmware-sdk-G2)
- [WAGO PFC HowTos](https://github.com/WAGO/pfc-howtos)
  - [Building Rust Executables](https://github.com/WAGO/pfc-howtos/tree/master/HowTo_BuildRustExecutables)

## License

This project is licensed under the MIT License - see the [LICENSE](LICENSE)
file for details.

## Disclaimer

This library interacts with proprietary WAGO systems. Ensure compliance with
all relevant licensing and usage policies when using it in your projects.
