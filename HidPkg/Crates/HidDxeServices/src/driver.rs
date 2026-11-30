//! Common startup and component dispatch for standalone HID DXE drivers.
//!
//! Copyright (c) Microsoft Corporation. All rights reserved.
//! SPDX-License-Identifier: BSD-2-Clause-Patent

use alloc::boxed::Box;
use patina::{
    component::{Component, Storage},
    error::{EfiError, Result},
};

/// Dispatches one HID component using services registered by its DXE entry point.
pub fn dispatch_component(storage: &mut Storage, mut component: Box<dyn Component>) -> Result<()> {
    if !component.initialize(storage) {
        log::error!("HID component initialization failed: {:?}", component.metadata());
        return Err(EfiError::NotReady);
    }
    if !component.run(storage)? {
        log::error!("HID component dependencies unavailable: {:?}", component.metadata());
        return Err(EfiError::NotReady);
    }
    Ok(())
}

#[cfg(target_os = "uefi")]
pub use firmware::entry_point;

#[cfg(target_os = "uefi")]
mod firmware {
    extern crate alloc;

    use crate::DxeServices;
    use alloc::boxed::Box;
    use core::panic::PanicInfo;
    use patina::{
        component::{
            Storage,
            service::uefi_services::{
                handle::Handle,
                tpl::{Tpl, TplServicesExt},
            },
        },
        uefi::runtime_services::StandardRuntimeServices,
    };
    use r_efi::efi;
    use rust_advanced_logger_dxe::{DEBUG_ERROR, DEBUG_INFO, DEBUG_VERBOSE, DEBUG_WARN, debugln, init_debug};
    use rust_boot_services_allocator_dxe::GLOBAL_ALLOCATOR;

    struct AdvancedLogger;
    static LOGGER: AdvancedLogger = AdvancedLogger;

    impl log::Log for AdvancedLogger {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }

        fn log(&self, record: &log::Record<'_>) {
            let level = match record.level() {
                log::Level::Error => DEBUG_ERROR,
                log::Level::Warn => DEBUG_WARN,
                log::Level::Info => DEBUG_INFO,
                log::Level::Debug | log::Level::Trace => DEBUG_VERBOSE,
            };
            debugln!(level, "[{}] {}", record.target(), record.args());
        }

        fn flush(&self) {}
    }

    /// Initializes a standalone DXE image and installs its HID component.
    ///
    /// # Safety
    /// The image handle and system table must satisfy the UEFI image entry-point contract.
    pub unsafe fn entry_point(
        image: efi::Handle,
        table: *const efi::SystemTable,
        driver_name: &str,
        install_component: fn(&mut Storage) -> patina::error::Result<()>,
    ) -> efi::Status {
        let Some(image) = Handle::from_raw(image) else {
            return efi::Status::INVALID_PARAMETER;
        };
        // SAFETY: The UEFI image entry-point contract supplies a valid system table.
        let Some(table) = (unsafe { table.as_ref() }) else {
            return efi::Status::INVALID_PARAMETER;
        };
        // SAFETY: Firmware service tables remain valid throughout the boot-services phase.
        let Some(boot) = (unsafe { table.boot_services.as_ref() }) else {
            return efi::Status::INVALID_PARAMETER;
        };
        if table.runtime_services.is_null() {
            return efi::Status::INVALID_PARAMETER;
        }
        GLOBAL_ALLOCATOR.init(table.boot_services);
        // SAFETY: boot_services is the validated firmware table, valid until ExitBootServices.
        unsafe { init_debug(table.boot_services) };
        if let Err(error) = log::set_logger(&LOGGER) {
            debugln!(DEBUG_ERROR, "[{}] Failed to initialize logging: {}", driver_name, error);
            return efi::Status::DEVICE_ERROR;
        }
        log::set_max_level(log::LevelFilter::Info);

        // The SDK services and installed protocol callbacks must outlive the entry point.
        let services = Box::leak(Box::new(DxeServices::new(boot, image)));
        if let Err(error) = services.initialize() {
            log::error!("Failed to initialize HID callback services: {error:?}");
            return patina::error::EfiError::from(error).into();
        }
        let mut storage = Storage::new();
        storage.set_image_handle(image.as_raw());
        storage.set_runtime_services(StandardRuntimeServices::new(table.runtime_services));
        storage.add_service(&*services);
        // Do not dispatch protocol notifications until startup has committed or rolled back.
        let _tpl = services.raise(Tpl::Notify);
        match install_component(&mut storage) {
            Ok(()) => {
                services.commit();
                log::info!("{driver_name}: Installed HID driver binding");
                efi::Status::SUCCESS
            }
            Err(error) => {
                log::error!("{driver_name}: Failed to install HID component: {error:?}");
                services.rollback().expect("Cannot unload HID image with live driver bindings");
                error.into()
            }
        }
    }

    #[panic_handler]
    fn panic(info: &PanicInfo<'_>) -> ! {
        debugln!(DEBUG_ERROR, "[HID DXE] Panic: {}", info);
        loop {
            core::hint::spin_loop();
        }
    }
}
