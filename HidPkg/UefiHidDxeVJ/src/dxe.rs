//! Standalone DXE integration for the Patina UEFI HID component.
//!
//! Copyright (c) Microsoft Corporation. All rights reserved.
//! SPDX-License-Identifier: BSD-2-Clause-Patent

use patina::{
    component::{IntoComponent, Storage},
    error::Result,
};

/// Installs the HidIo-consuming UEFI input driver binding.
pub fn install_component(storage: &mut Storage) -> Result<()> {
    hid_dxe_services::driver::dispatch_component(storage, crate::UefiHidComponent.into_component())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::boxed::Box;
    use patina::{
        component::service::{
            IntoService,
            uefi_services::{
                event::{EventServices, MockEventServices},
                handle::Handle,
                protocol::{MockProtocolServices, ProtocolError, ProtocolServices},
                timer_event::{MockTimerEventServices, TimerEventServices},
                tpl::{MockTplServices, TplServices},
            },
        },
        error::EfiError,
        uefi::runtime_services::StandardRuntimeServices,
    };
    use r_efi::efi;

    struct TestService<T: ?Sized + 'static>(Box<T>);

    impl<T: ?Sized + 'static> IntoService for TestService<T> {
        fn register(self, storage: &mut Storage) {
            let service: &'static T = Box::leak(self.0);
            Self::register_service::<T>(storage, Box::leak(Box::new(service)));
        }
    }

    fn storage(protocols: MockProtocolServices) -> Storage {
        let mut storage = Storage::new();
        // Component dispatch only stores this token for Ctrl-Alt-Del; tests never call runtime services.
        storage.set_runtime_services(StandardRuntimeServices::new(core::ptr::NonNull::dangling().as_ptr()));
        storage.add_service(TestService::<dyn ProtocolServices>(Box::new(protocols)));
        storage.add_service(TestService::<dyn EventServices>(Box::new(MockEventServices::new())));
        storage.add_service(TestService::<dyn TimerEventServices>(Box::new(MockTimerEventServices::new())));
        storage.add_service(TestService::<dyn TplServices>(Box::new(MockTplServices::new())));
        storage
    }

    #[test]
    fn installs_only_the_uefi_hid_binding() {
        let mut protocols = MockProtocolServices::new();
        protocols.expect_register_agent().once().returning(|| Ok(Handle::from_raw(0x1000 as efi::Handle).unwrap()));
        protocols.expect_image_handle().once().returning(|| Handle::from_raw(0x2000 as efi::Handle).unwrap());
        protocols.expect_install_interface().once().returning(|handle, guid, interface| {
            assert_eq!(guid, efi::protocols::driver_binding::PROTOCOL_GUID);
            // SAFETY: The component just allocated this driver binding interface before installing it.
            let binding = unsafe { &*interface.as_raw().cast::<efi::protocols::driver_binding::Protocol>() };
            assert_eq!(binding.image_handle, 0x2000 as efi::Handle);
            assert_eq!(binding.driver_binding_handle, handle.unwrap().as_raw());
            Ok(handle.unwrap())
        });
        assert_eq!(install_component(&mut storage(protocols)), Ok(()));
    }

    #[test]
    fn component_failure_is_propagated() {
        let mut protocols = MockProtocolServices::new();
        protocols.expect_register_agent().once().returning(|| Err(ProtocolError::OutOfResources));
        assert_eq!(install_component(&mut storage(protocols)), Err(EfiError::OutOfResources));
    }

    #[test]
    fn missing_services_are_not_reported_as_success() {
        assert_eq!(install_component(&mut Storage::new()), Err(EfiError::NotReady));
    }
}
