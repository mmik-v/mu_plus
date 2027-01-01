// Copyright (c) Microsoft Corporation. All rights reserved.
// SPDX-License-Identifier: BSD-2-Clause-Patent

use alloc::vec::Vec;
use hii_keyboard_layout::{get_japanese_106_keyboard_layout, get_keyboard_pkg_list_buffer, get_us_104_keyboard_layout};

include!(concat!(env!("OUT_DIR"), "/keyboard_layout.rs"));

pub(crate) fn default_keyboard_pkg_list_buffer() -> Vec<u8> {
    let layout = match KEYBOARD_LAYOUT {
        0 => get_us_104_keyboard_layout(),
        1 => get_japanese_106_keyboard_layout(),
        _ => unreachable!("keyboard layout PCD is validated at build time"),
    };
    get_keyboard_pkg_list_buffer(layout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hii_keyboard_layout::HiiKeyboardPkgList;
    use scroll::Pread;

    #[test]
    fn installed_package_uses_build_time_keyboard_layout() {
        let buffer = default_keyboard_pkg_list_buffer();
        let package: HiiKeyboardPkgList = buffer.pread(0).unwrap();
        let expected =
            if KEYBOARD_LAYOUT == 0 { get_us_104_keyboard_layout() } else { get_japanese_106_keyboard_layout() };
        assert_eq!(package.package.layouts, [expected]);
    }
}
