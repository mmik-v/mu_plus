// Copyright (c) Microsoft Corporation. All rights reserved.
// SPDX-License-Identifier: BSD-2-Clause-Patent

mod build_support;

use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=UEFI_HID_AUTOGEN_HEADER");
    println!("cargo:rerun-if-env-changed=CARGO_TARGET_DIR");
    println!("cargo:rerun-if-changed=build_support.rs");

    // EDK2's cargo-make invocation uses the module DEBUG directory as CARGO_TARGET_DIR.
    let header = env::var_os("UEFI_HID_AUTOGEN_HEADER").map(PathBuf::from).or_else(|| {
        env::var_os("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .map(|directory| directory.join("AutoGen.h"))
            .filter(|path| path.is_file())
    });
    let layout = if let Some(header) = header {
        println!("cargo:rerun-if-changed={}", header.display());
        let contents = fs::read_to_string(&header).expect("failed to read UEFI HID AutoGen.h");
        build_support::keyboard_layout_pcd(&contents).expect("invalid UEFI HID keyboard layout PCD")
    } else {
        assert_ne!(
            env::var("CARGO_CFG_TARGET_OS").as_deref(),
            Ok("uefi"),
            "UEFI builds require EDK2 AutoGen.h; use stuart_build or set UEFI_HID_AUTOGEN_HEADER"
        );
        1 // Preserve the Japanese default for host tests without EDK2.
    };
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo did not set OUT_DIR"));
    fs::write(output.join("keyboard_layout.rs"), format!("const KEYBOARD_LAYOUT: u8 = {layout};\n"))
        .expect("failed to write UEFI HID keyboard layout configuration");
    println!("cargo:warning=UefiHidDxeV2 PcdHidKeyboardLayout={layout}");
}
