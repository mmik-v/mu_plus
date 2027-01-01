# Build-time keyboard layout

`UefiHidDxeV2` uses the FixedAtBuild PCD
`gHidPkgTokenSpaceGuid.PcdHidKeyboardLayout` to select its fallback keyboard layout:

| Value | Layout |
| --- | --- |
| `0` | US-104 |
| `1` | Japanese-106, alphanumeric mode (default) |

The Japanese yen-labelled key emits ASCII backslash. Kana/IME conversion is not
implemented. An already active HII keyboard layout takes precedence over this
fallback. This setting does not change the operating system keyboard layout.

## Msft883RotPkg

From the Devices repository root, with the Stuart environment activated:

```bash
# US-104, DEBUG, traditional EDK2 core
stuart_build -c Platform/Surface/Sc8480xp/Msft883RotPkg/PlatformBuild.py \
  TARGET=DEBUG PROFILE=DEV_EDK_CORE 'BLD_*_HID_KEYBOARD_LAYOUT=0'

# Japanese-106
stuart_build -c Platform/Surface/Sc8480xp/Msft883RotPkg/PlatformBuild.py \
  TARGET=DEBUG PROFILE=DEV_EDK_CORE 'BLD_*_HID_KEYBOARD_LAYOUT=1'
```

Omitting `BLD_*_HID_KEYBOARD_LAYOUT` selects Japanese-106. The DSC maps this build
define to the PCD; the Rust code does not read the define directly. The layout
selection is independent of the DXE core, so it also applies to Patina builds.

## Other EDK2 platforms

Set the PCD in the platform DSC:

```ini
[PcdsFixedAtBuild]
  gHidPkgTokenSpaceGuid.PcdHidKeyboardLayout|0
```

The driver INF consumes this PCD through `[FixedPcd]`. EDK2 resolves its value in
the module's `DEBUG/AutoGen.h`. The Rust build script reads that header and
generates a constant in Cargo's `OUT_DIR`. Unsupported values fail the build.
There is no runtime PCD service or NVRAM variable involved.

The existing EDK2 cargo-make invocation sets `CARGO_TARGET_DIR` to the module's
`DEBUG` directory. Cargo tracks changes to the header and rebuilds the selection
when the PCD changes; a clean build is not required.

## Direct Cargo validation

Host tests without EDK2 retain the Japanese default. To validate the actual
resolved PCD, explicitly provide the generated header:

```bash
export UEFI_HID_AUTOGEN_HEADER="$PWD/Build/Msft883RotPkg/DEBUG_CLANGDWARF/AARCH64/HidPkg/UefiHidDxeV2/UefiHidDxeV2/DEBUG/AutoGen.h"
cargo test -p HiiKeyboardLayout -p UefiHidDxeV2 --lib
cargo check -p UefiHidDxeV2 --target aarch64-unknown-uefi
unset UEFI_HID_AUTOGEN_HEADER
```

Direct UEFI Cargo builds require this header if `CARGO_TARGET_DIR` does not point
to EDK2's module `DEBUG` directory. Missing or malformed PCD definitions fail
instead of silently selecting a layout. The build log reports
`UefiHidDxeV2 PcdHidKeyboardLayout=0` or `=1`.

This PCD affects only `UefiHidDxeV2`. The layout crate's
`get_default_keyboard_layout()` remains Japanese for its other consumers.
