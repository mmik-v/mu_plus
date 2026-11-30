UefiHidDxeVJ
============

This standalone DXE driver contains the Patina ``uefi_hid`` component. It
consumes HidIo and produces SimpleTextInput, SimpleTextInputEx, and AbsolutePointer.
Ctrl-Alt-Delete reset support is enabled by default.

USB HID support is a separate driver in ``../UsbHidDxeVJ``, mirroring the
separation between UefiHidDxe and UsbHidDxe. UefiHidDxeVJ can consume HidIo
from UsbHidDxeVJ or another compatible HID transport driver.

The component source and its tests were imported from
``john_patina`` commit ``f5721277e69ebbc5248a8abc1ab3c1685b11d7d2``.
Their Apache-2.0 notices and license are retained. The local component
manifest merges the component dependencies and features into this driver crate.
All component code is directly under ``src/``; ``src/dxe.rs`` provides the
standalone driver dispatch and its integration tests.
Test-only changes keep dummy callbacks distinct under LTO. Rust formatting follows
HidPkg's repository configuration.

Integration
-----------

``../Crates/HidDxeServices`` provides the shared UEFI service adapters and
DXE initialization code. ``src/main.rs`` uses it to initialize allocation and
Advanced Logger output, supply Runtime Services, and dispatch only the UEFI
HID component. Installed interfaces are rolled back if startup fails, and
callback contexts are retained until pending notifications can no longer
access them.

Patina is pinned to 24.2.0 for these drivers. Existing drivers retain
their existing SDK dependencies. The INF waits for the Timer Architectural
Protocol before providing timer services.

The driver is registered in HidPkg.dsc and both Cargo workspaces. To select
it in a platform image, include ``HidPkg/UefiHidDxeVJ/UefiHidDxeVJ.inf`` in
the platform DSC and firmware-volume FDF instead of its existing UEFI HID
console-input driver. Select ``HidPkg/UsbHidDxeVJ/UsbHidDxeVJ.inf`` separately
to replace the USB HID producer. The 879_MIA platform selects both VJ
drivers; other platform selections are unchanged.

Validation
----------

From the Devices workspace root::

    cargo test -p HidDxeServices -p UefiHidDxeVJ -p UsbHidDxeVJ
    cargo clippy -p HidDxeServices -p UefiHidDxeVJ -p UsbHidDxeVJ --all-targets -- -D warnings
    cargo fmt -p HidDxeServices -p UefiHidDxeVJ -p UsbHidDxeVJ -- --check
    cargo make -e "RUSTFLAGS=-C link-arg=/base:0x0 -C link-arg=/subsystem:efi_boot_service_driver" build UefiHidDxeVJ,UsbHidDxeVJ

The workspace build task targets AArch64 by default. Firmware hardware
validation is still required for enumeration, console input, and USB error
recovery on the target platform.
