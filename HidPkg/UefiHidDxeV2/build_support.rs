// Copyright (c) Microsoft Corporation. All rights reserved.
// SPDX-License-Identifier: BSD-2-Clause-Patent

pub fn keyboard_layout_pcd(header: &str) -> Result<u8, &'static str> {
    let mut values = header.lines().filter_map(|line| {
        let mut fields = line.split_whitespace();
        if fields.next() == Some("#define") && fields.next() == Some("_PCD_VALUE_PcdHidKeyboardLayout") {
            Some(fields.collect::<Vec<_>>().join(""))
        } else {
            None
        }
    });
    let value = values.next().ok_or("AutoGen.h does not define PcdHidKeyboardLayout")?;
    if values.next().is_some() {
        return Err("AutoGen.h defines PcdHidKeyboardLayout more than once");
    }
    let value = value.trim_matches(['(', ')']).trim_end_matches(['u', 'U', 'l', 'L']);
    let value = if let Some(hex) = value.strip_prefix("0x").or_else(|| value.strip_prefix("0X")) {
        u8::from_str_radix(hex, 16)
    } else {
        value.parse::<u8>()
    }
    .map_err(|_| "PcdHidKeyboardLayout must be an integer literal")?;
    match value {
        0 | 1 => Ok(value),
        _ => Err("PcdHidKeyboardLayout must be 0 (US-104) or 1 (Japanese-106)"),
    }
}

#[cfg(test)]
mod tests {
    use super::keyboard_layout_pcd;

    #[test]
    fn parses_resolved_keyboard_layout_pcd() {
        for (literal, expected) in [("0", 0), ("1U", 1), ("(0x00U)", 0), ("0X01", 1)] {
            let header = format!("#define UNRELATED 7\n#define _PCD_VALUE_PcdHidKeyboardLayout {literal}\n");
            assert_eq!(keyboard_layout_pcd(&header), Ok(expected));
        }
    }

    #[test]
    fn rejects_missing_duplicate_and_invalid_keyboard_layout_pcd() {
        for header in [
            "#define UNRELATED 1",
            "#define _PCD_VALUE_PcdHidKeyboardLayout 0\n#define _PCD_VALUE_PcdHidKeyboardLayout 1",
            "#define _PCD_VALUE_PcdHidKeyboardLayout 2",
            "#define _PCD_VALUE_PcdHidKeyboardLayout 256",
            "#define _PCD_VALUE_PcdHidKeyboardLayout UNKNOWN",
            "#define _PCD_VALUE_PcdHidKeyboardLayout 0+1",
        ] {
            assert!(keyboard_layout_pcd(header).is_err(), "{header}");
        }
    }
}
