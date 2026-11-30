//! USB HID DXE driver producing the HidIo protocol.
//!
//! Copyright (c) Microsoft Corporation. All rights reserved.
//! SPDX-License-Identifier: BSD-2-Clause-Patent

#![cfg_attr(target_os = "uefi", no_std)]
#![cfg_attr(target_os = "uefi", no_main)]

#[cfg(target_os = "uefi")]
#[unsafe(no_mangle)]
unsafe extern "efiapi" fn efi_main(
    image: r_efi::efi::Handle,
    table: *const r_efi::efi::SystemTable,
) -> r_efi::efi::Status {
    // SAFETY: Forward the firmware-provided image handle and system table unchanged.
    unsafe {
        hid_dxe_services::driver::entry_point(image, table, env!("CARGO_PKG_NAME"), usb_hid_dxe_vj::install_component)
    }
}

#[cfg(not(target_os = "uefi"))]
fn main() {}
