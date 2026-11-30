<!-- Copyright (c) Microsoft Corporation. SPDX-License-Identifier: Apache-2.0 -->
# USB HID

## Overview

This Patina component provides USB Human Interface Device support for UEFI by consuming the
`EFI_USB_IO_PROTOCOL` on USB HID device controllers and producing the
[HidIo](https://github.com/microsoft/mu_plus/blob/release/202502/HidPkg/Include/Protocol/HidIo.h) protocol for
each managed device.

The HidIo protocol is then consumed by downstream components (e.g. `uefi_hid`) to provide keyboard, pointer, and
other HID input support.

## Architecture

The component installs a UEFI Driver Binding that manages USB HID device instances. The driver follows the standard
UEFI Driver Model:

1. **Supported** — checks if a controller has USB IO with HID interface class.
2. **Start** — reads USB descriptors, configures report protocol mode for boot devices, and installs the HidIo
   protocol on the controller handle.
3. **Stop** — shuts down async transfers, uninstalls the protocol, and frees resources.

Asynchronous input reports are delivered via USB interrupt-in transfers. A timer-based delayed recovery mechanism
handles USB transfer errors.

## Modules

| Module | Description |
| --- | --- |
| `dxe` | Standalone DXE component dispatch and integration tests. |
| `control_transfers` | USB control transfer helpers for HID devices (set protocol, set/get report). |
| `descriptors` | USB descriptor reading for HID devices (HID descriptor, report descriptor). |
| `device` | Per-device state for USB HID devices. |
| `driver` | Driver binding implementation that manages USB HID device instances on controllers. |
| `hid_io_impl` | HidIoProtocol function pointer implementations — delegates to USB IO operations. |
| `interrupt_transfers` | Async interrupt transfer management and error recovery. |

## Dependencies

Key crate dependencies (see `Cargo.toml` for the full list):

- [`patina`](https://crates.io/crates/patina) — Patina component SDK (UEFI services: protocol, event, timer, and TPL services;
  driver binding).
- [`r-efi`](https://crates.io/crates/r-efi) — Rust UEFI type definitions.

## Platform Integration

The component and standalone DXE entry point are part of the `UsbHidDxeVJ` crate.
All component modules are directly under `src/`, and component features and dependencies
are defined in the driver folder's `Cargo.toml`. See [DXE integration](ReadMe.rst) for
platform DSC/FDF selection and firmware build commands.

The driver binding will automatically attach to any controller that exposes the USB IO protocol with a HID interface
class. A HidIo consumer (e.g. [`UefiHidDxeVJ`](../UefiHidDxeVJ)) must be present in the platform firmware for the produced
HidIo protocol to be functional.

## Testing

Unit tests use `mockall` and `patina`'s mock UEFI services:

```sh
cargo test -p UsbHidDxeVJ
```
