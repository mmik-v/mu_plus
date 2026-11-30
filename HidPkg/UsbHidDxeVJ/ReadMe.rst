UsbHidDxeVJ
===========

This standalone DXE driver contains the Patina ``usb_hid`` component. Like
UsbHidDxe, it consumes USB IO on USB HID devices and produces HidIo. It does
not include the UEFI keyboard or pointer handlers; those remain in the
separate ``../UefiHidDxeVJ`` driver and can consume its HidIo protocols.

The component source and its tests were imported from ``john_patina`` commit
``f5721277e69ebbc5248a8abc1ab3c1685b11d7d2``. Their Apache-2.0 notices and
license are retained. The local manifest merges the component dependencies
and features into this driver crate. All component code is directly under
``src/``; ``src/dxe.rs`` provides the standalone driver dispatch and its
integration tests. Test-only changes keep callbacks distinct under LTO and isolate USB request
capture from immutable protocol references.

Integration
-----------

The driver shares its UEFI service adapters and DXE startup code with
UefiHidDxeVJ through ``../Crates/HidDxeServices``. Neither driver depends on
the other's component. Patina is pinned to 24.2.0, and the INF waits for the
Timer Architectural Protocol before providing timer services.

The driver is registered in HidPkg.dsc and both Cargo workspaces. To select
it in a platform image, replace ``HidPkg/UsbHidDxe/UsbHidDxe.inf`` with
``HidPkg/UsbHidDxeVJ/UsbHidDxeVJ.inf`` in the platform DSC and firmware-volume
FDF. Select the UEFI console-input driver separately. The 879_MIA platform
selects both VJ drivers; other platform selections are unchanged.

Validation
----------

From the Devices workspace root::

    cargo test -p HidDxeServices -p UsbHidDxeVJ
    cargo clippy -p HidDxeServices -p UsbHidDxeVJ --all-targets -- -D warnings
    cargo fmt -p HidDxeServices -p UsbHidDxeVJ -- --check
    cargo make -e "RUSTFLAGS=-C link-arg=/base:0x0 -C link-arg=/subsystem:efi_boot_service_driver" build UsbHidDxeVJ

The workspace build task targets AArch64 by default. USB enumeration,
input delivery, and transfer-error recovery still need hardware validation.
