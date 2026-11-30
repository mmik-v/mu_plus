//! Bridges Patina component services to an existing UEFI DXE core.
//!
//! Copyright (c) Microsoft Corporation. All rights reserved.
//! SPDX-License-Identifier: BSD-2-Clause-Patent

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod driver;

use alloc::{boxed::Box, collections::BTreeMap, rc::Rc, vec::Vec};
use core::{
    cell::{Cell, RefCell},
    ffi::c_void,
    ptr,
    time::Duration,
};
use patina::{
    BinaryGuid,
    component::service::{
        IntoService,
        uefi_services::{
            event::{Event, EventError, EventNotifyCallback, EventServices},
            handle::Handle,
            protocol::{
                NotifyCallback, NotifyRegistration, OpenAttributes, ProtocolError, ProtocolPtr, ProtocolServices,
            },
            timer_event::{TimerEventServices, TimerType},
            tpl::{PreviousTpl, Tpl, TplServices, TplServicesExt},
        },
    },
    error::EfiError,
};
use r_efi::efi;

const AGENT_GUID: BinaryGuid = BinaryGuid::from_string("7d1593ed-f83d-4870-8545-2d2601b602f6");
type NotifyKey = Rc<Cell<*mut c_void>>;

struct EventContext {
    callback: RefCell<Option<EventNotifyCallback>>,
}

impl EventContext {
    fn invoke(&self, event: Event) {
        // Release the borrow before calling user code, which may close this event.
        let callback = self.callback.borrow_mut().take();
        if let Some(mut callback) = callback {
            callback(event);
            *self.callback.borrow_mut() = Some(callback);
        }
    }
}

unsafe extern "efiapi" fn event_notify(event: efi::Event, context: *mut c_void) {
    let context = context.cast::<EventContext>();
    // SAFETY: The event map owns this Rc until CloseEvent. Clone it before invoking
    // user code so closing this event (or an ancestor callback's event) is safe.
    let context = unsafe {
        Rc::increment_strong_count(context);
        Rc::from_raw(context)
    };
    context.invoke(Event::from_raw(event).expect("UEFI returned a null event"));
}

struct InstalledInterface {
    handle: Handle,
    guid: BinaryGuid,
    interface: *mut c_void,
}

/// UEFI-backed services. The firmware tables must remain valid until ExitBootServices.
#[derive(IntoService)]
#[service(dyn ProtocolServices, dyn EventServices, dyn TimerEventServices, dyn TplServices)]
pub struct DxeServices {
    boot: &'static efi::BootServices,
    image: Handle,
    events: RefCell<BTreeMap<usize, Rc<EventContext>>>,
    registrations: RefCell<BTreeMap<usize, NotifyKey>>,
    retired_events: RefCell<Vec<Rc<EventContext>>>,
    cleanup_event: Cell<Option<Event>>,
    startup_interfaces: RefCell<Option<Vec<InstalledInterface>>>,
}

impl DxeServices {
    /// Creates service adapters for a boot-services driver.
    pub fn new(boot: &'static efi::BootServices, image: Handle) -> Self {
        Self {
            boot,
            image,
            events: RefCell::new(BTreeMap::new()),
            registrations: RefCell::new(BTreeMap::new()),
            retired_events: RefCell::new(Vec::new()),
            cleanup_event: Cell::new(None),
            startup_interfaces: RefCell::new(Some(Vec::new())),
        }
    }

    /// Initializes deferred callback cleanup before exposing these services to components.
    pub fn initialize(&'static self) -> Result<(), EventError> {
        let event = self.create_event(
            Tpl::Callback,
            Box::new(move |_| {
                let retired = {
                    let _tpl = self.raise(Tpl::Notify);
                    core::mem::take(&mut *self.retired_events.borrow_mut())
                };
                drop(retired);
            }),
        )?;
        self.cleanup_event.set(Some(event));
        Ok(())
    }

    /// Stops recording installations after both components have started successfully.
    pub fn commit(&self) {
        self.startup_interfaces.borrow_mut().take();
    }

    /// Removes startup protocols before returning an entry-point error (and unloading).
    pub fn rollback(&self) -> Result<(), ProtocolError> {
        let interfaces = self.startup_interfaces.borrow_mut().take().ok_or(ProtocolError::InvalidParameter)?;
        for interface in interfaces.into_iter().rev() {
            self.uninstall_raw(interface.handle, interface.guid, interface.interface)?;
        }
        if let Some(event) = self.cleanup_event.take() {
            self.close_event(event).map_err(|error| ProtocolError::from(EfiError::from(error)))?;
        }
        self.retired_events.borrow_mut().clear();
        Ok(())
    }

    fn install_raw(
        &self,
        handle: Option<Handle>,
        mut guid: BinaryGuid,
        interface: *mut c_void,
    ) -> Result<Handle, ProtocolError> {
        let mut handle = handle.map_or(ptr::null_mut(), |handle| handle.as_raw());
        // SAFETY: UEFI copies the GUID; the interface lifetime is managed by the caller.
        let status = unsafe {
            (self.boot.install_protocol_interface)(
                &mut handle,
                guid.as_mut_efi_guid(),
                efi::NATIVE_INTERFACE,
                interface,
            )
        };
        protocol_result(status)?;
        let handle = Handle::from_raw(handle).ok_or(ProtocolError::Internal)?;
        if let Some(interfaces) = self.startup_interfaces.borrow_mut().as_mut() {
            interfaces.push(InstalledInterface { handle, guid, interface });
        }
        Ok(handle)
    }

    fn uninstall_raw(&self, handle: Handle, mut guid: BinaryGuid, interface: *mut c_void) -> Result<(), ProtocolError> {
        // SAFETY: The handle and interface identify a protocol previously installed in UEFI.
        protocol_result(unsafe {
            (self.boot.uninstall_protocol_interface)(handle.as_raw(), guid.as_mut_efi_guid(), interface)
        })
    }

    fn handles(
        &self,
        search: u32,
        mut guid: BinaryGuid,
        registration: *mut c_void,
    ) -> Result<Vec<Handle>, ProtocolError> {
        let mut count = 0;
        let mut buffer = ptr::null_mut();
        // SAFETY: Output pointers are valid; UEFI allocates the returned handle buffer.
        let status = unsafe {
            (self.boot.locate_handle_buffer)(search, guid.as_mut_efi_guid(), registration, &mut count, &mut buffer)
        };
        if status == efi::Status::NOT_FOUND {
            return Ok(Vec::new());
        }
        protocol_result(status)?;
        if buffer.is_null() {
            return Err(ProtocolError::Internal);
        }
        // SAFETY: On success, the firmware returns count initialized handles in buffer.
        let handles = unsafe { core::slice::from_raw_parts(buffer, count) }
            .iter()
            .map(|&handle| Handle::from_raw(handle).ok_or(ProtocolError::Internal))
            .collect();
        // SAFETY: buffer was allocated by LocateHandleBuffer and has been copied above.
        protocol_result(unsafe { (self.boot.free_pool)(buffer.cast()) })?;
        handles
    }

    fn create(
        &self,
        event_type: u32,
        tpl: Tpl,
        mut group: Option<BinaryGuid>,
        callback: Option<EventNotifyCallback>,
    ) -> Result<Event, EventError> {
        if callback.is_some() && !matches!(tpl, Tpl::Callback | Tpl::Notify) {
            return Err(EventError::InvalidParameter);
        }
        let context = callback.map(|callback| Rc::new(EventContext { callback: RefCell::new(Some(callback)) }));
        let context_ptr = context.as_ref().map_or(ptr::null_mut(), |context| Rc::as_ptr(context) as *mut c_void);
        let mut event = ptr::null_mut();
        // SAFETY: The Rc is retained in self.events until the firmware event is closed.
        // CreateEventEx copies the optional group GUID during this call.
        let status = unsafe {
            (self.boot.create_event_ex)(
                event_type,
                raw_tpl(tpl),
                context.as_ref().map(|_| event_notify as efi::EventNotify),
                context_ptr,
                group.as_mut().map_or(ptr::null_mut(), |guid| guid.as_mut_efi_guid()),
                &mut event,
            )
        };
        event_result(status)?;
        let event = Event::from_raw(event).ok_or(EventError::Internal)?;
        if let Some(context) = context {
            let _tpl = self.raise(Tpl::Notify);
            self.events.borrow_mut().insert(event.as_raw() as usize, context);
        }
        Ok(event)
    }
}

impl ProtocolServices for DxeServices {
    fn install_interface(
        &self,
        handle: Option<Handle>,
        protocol: BinaryGuid,
        interface: ProtocolPtr,
    ) -> Result<Handle, ProtocolError> {
        self.install_raw(handle, protocol, interface.as_raw())
    }

    fn uninstall_interface(
        &self,
        handle: Handle,
        protocol: BinaryGuid,
        interface: ProtocolPtr,
    ) -> Result<(), ProtocolError> {
        self.uninstall_raw(handle, protocol, interface.as_raw())
    }

    fn install_marker(&self, handle: Option<Handle>, protocol: BinaryGuid) -> Result<Handle, ProtocolError> {
        self.install_raw(handle, protocol, ptr::null_mut())
    }

    fn uninstall_marker(&self, handle: Handle, protocol: BinaryGuid) -> Result<(), ProtocolError> {
        self.uninstall_raw(handle, protocol, ptr::null_mut())
    }

    fn locate_interface(&self, mut protocol: BinaryGuid) -> Result<ProtocolPtr, ProtocolError> {
        let mut interface = ptr::null_mut();
        // SAFETY: Both GUID and output pointer are valid for the duration of the call.
        protocol_result(unsafe {
            (self.boot.locate_protocol)(protocol.as_mut_efi_guid(), ptr::null_mut(), &mut interface)
        })?;
        ProtocolPtr::from_raw(interface).ok_or(ProtocolError::NotFound)
    }

    fn locate_handles(&self, protocol: BinaryGuid) -> Result<Vec<Handle>, ProtocolError> {
        self.handles(efi::BY_PROTOCOL, protocol, ptr::null_mut())
    }

    fn interface_on_handle(&self, handle: Handle, mut protocol: BinaryGuid) -> Result<ProtocolPtr, ProtocolError> {
        let mut interface = ptr::null_mut();
        // SAFETY: UEFI validates the opaque handle and writes the interface pointer.
        protocol_result(unsafe {
            (self.boot.handle_protocol)(handle.as_raw(), protocol.as_mut_efi_guid(), &mut interface)
        })?;
        ProtocolPtr::from_raw(interface).ok_or(ProtocolError::NotFound)
    }

    fn open_interface(
        &self,
        handle: Handle,
        mut protocol: BinaryGuid,
        agent: Handle,
        attributes: OpenAttributes,
    ) -> Result<ProtocolPtr, ProtocolError> {
        let mut interface = ptr::null_mut();
        // SAFETY: All handles are opaque UEFI tokens; UEFI validates the requested access.
        protocol_result(unsafe {
            (self.boot.open_protocol)(
                handle.as_raw(),
                protocol.as_mut_efi_guid(),
                &mut interface,
                agent.as_raw(),
                attributes.controller(handle).map_or(ptr::null_mut(), |handle| handle.as_raw()),
                attributes.bits(),
            )
        })?;
        ProtocolPtr::from_raw(interface).ok_or(ProtocolError::NotFound)
    }

    fn close_interface(
        &self,
        handle: Handle,
        mut protocol: BinaryGuid,
        agent: Handle,
        controller: Option<Handle>,
    ) -> Result<(), ProtocolError> {
        // SAFETY: These tokens identify a recorded UEFI protocol open.
        protocol_result(unsafe {
            (self.boot.close_protocol)(
                handle.as_raw(),
                protocol.as_mut_efi_guid(),
                agent.as_raw(),
                controller.map_or(ptr::null_mut(), |handle| handle.as_raw()),
            )
        })
    }

    fn register_agent(&self) -> Result<Handle, ProtocolError> {
        self.install_marker(None, AGENT_GUID)
    }

    fn image_handle(&self) -> Handle {
        self.image
    }

    fn register_install_notify(
        &self,
        mut protocol: BinaryGuid,
        notify_tpl: Tpl,
        mut callback: NotifyCallback,
    ) -> Result<NotifyRegistration, ProtocolError> {
        if !matches!(notify_tpl, Tpl::Callback | Tpl::Notify) {
            return Err(ProtocolError::InvalidParameter);
        }
        let registration = Rc::new(Cell::new(ptr::null_mut::<c_void>()));
        let key = registration.clone();
        let boot = self.boot;
        let image = self.image;
        let event = self
            .create_event(
                notify_tpl,
                Box::new(move |_| {
                    let services = Self::new(boot, image);
                    while !key.get().is_null() {
                        match services.handles(efi::BY_REGISTER_NOTIFY, protocol, key.get()) {
                            Ok(handles) if handles.is_empty() => break,
                            Ok(handles) => handles.into_iter().for_each(&mut callback),
                            Err(error) => {
                                log::error!("HID protocol notification failed: {error:?}");
                                break;
                            }
                        }
                    }
                }),
            )
            .map_err(|error| ProtocolError::from(EfiError::from(error)))?;
        let mut key = ptr::null_mut();
        let result = {
            let _tpl = self.raise(Tpl::Notify);
            // SAFETY: The event is live and UEFI writes an opaque registration key.
            let result = protocol_result(unsafe {
                (self.boot.register_protocol_notify)(protocol.as_mut_efi_guid(), event.as_raw(), &mut key)
            });
            registration.set(key);
            if result.is_ok() {
                self.registrations.borrow_mut().insert(event.as_raw() as usize, registration);
            }
            result
        };
        if let Err(error) = result {
            self.close_event(event).map_err(|error| ProtocolError::from(EfiError::from(error)))?;
            return Err(error);
        }
        if let Err(error) = self.signal_event(event) {
            self.close_event(event).map_err(|error| ProtocolError::from(EfiError::from(error)))?;
            return Err(ProtocolError::from(EfiError::from(error)));
        }
        Ok(NotifyRegistration::from_raw(event.as_raw(), key, ptr::null_mut()))
    }

    fn cancel_install_notify(&self, registration: NotifyRegistration) -> Result<(), ProtocolError> {
        let _tpl = self.raise(Tpl::Notify);
        if !self
            .registrations
            .borrow()
            .get(&(registration.event() as usize))
            .is_some_and(|key| key.get() == registration.registration())
        {
            return Err(ProtocolError::InvalidParameter);
        }
        let event = Event::from_raw(registration.event()).ok_or(ProtocolError::InvalidParameter)?;
        self.close_event(event).map_err(|error| ProtocolError::from(EfiError::from(error)))
    }
}

impl EventServices for DxeServices {
    fn create_event(&self, notify_tpl: Tpl, callback: EventNotifyCallback) -> Result<Event, EventError> {
        self.create(efi::EVT_NOTIFY_SIGNAL, notify_tpl, None, Some(callback))
    }

    fn create_event_for_group(
        &self,
        group: BinaryGuid,
        notify_tpl: Tpl,
        callback: EventNotifyCallback,
    ) -> Result<Event, EventError> {
        self.create(efi::EVT_NOTIFY_SIGNAL, notify_tpl, Some(group), Some(callback))
    }

    fn create_wait_event(&self, notify_tpl: Tpl, callback: EventNotifyCallback) -> Result<Event, EventError> {
        self.create(efi::EVT_NOTIFY_WAIT, notify_tpl, None, Some(callback))
    }

    fn signal_event(&self, event: Event) -> Result<(), EventError> {
        // SAFETY: UEFI validates the opaque event token.
        event_result(unsafe { (self.boot.signal_event)(event.as_raw()) })
    }

    fn signal_group(&self, group: BinaryGuid) -> Result<(), EventError> {
        let event = self.create_event_for_group(group, Tpl::Callback, Box::new(|_| {}))?;
        let result = self.signal_event(event);
        self.close_event(event)?;
        result
    }

    fn check_event(&self, event: Event) -> Result<bool, EventError> {
        // SAFETY: UEFI validates the opaque event token.
        match unsafe { (self.boot.check_event)(event.as_raw()) } {
            efi::Status::SUCCESS => Ok(true),
            efi::Status::NOT_READY => Ok(false),
            status => Err(EventError::from(EfiError::from(status))),
        }
    }

    fn close_event(&self, event: Event) -> Result<(), EventError> {
        {
            let _tpl = self.raise(Tpl::Notify);
            // SAFETY: No callback can start while CloseEvent removes the event.
            event_result(unsafe { (self.boot.close_event)(event.as_raw()) })?;
            if let Some(key) = self.registrations.borrow_mut().remove(&(event.as_raw() as usize)) {
                key.set(ptr::null_mut());
            }
            if let Some(context) = self.events.borrow_mut().remove(&(event.as_raw() as usize)) {
                // A higher-TPL callback may close an event just as its trampoline starts.
                // Defer reclamation to TPL_CALLBACK, which cannot preempt that trampoline.
                self.retired_events.borrow_mut().push(context);
            }
        }
        if let Some(cleanup) = self.cleanup_event.get() {
            self.signal_event(cleanup)?;
        }
        Ok(())
    }
}

impl TimerEventServices for DxeServices {
    fn create_timer_event(&self, notify_tpl: Tpl, callback: EventNotifyCallback) -> Result<Event, EventError> {
        self.create(efi::EVT_TIMER | efi::EVT_NOTIFY_SIGNAL, notify_tpl, None, Some(callback))
    }

    fn create_timer_event_no_notify(&self) -> Result<Event, EventError> {
        self.create(efi::EVT_TIMER, Tpl::Application, None, None)
    }

    fn set_timer(&self, event: Event, timer_type: TimerType) -> Result<(), EventError> {
        let (kind, ticks) = match timer_type {
            TimerType::Cancel => (efi::TIMER_CANCEL, 0),
            TimerType::Relative(duration) => (efi::TIMER_RELATIVE, timer_ticks(duration)?),
            TimerType::Periodic(duration) => (efi::TIMER_PERIODIC, timer_ticks(duration)?),
        };
        // SAFETY: UEFI validates the event; duration has been range-checked.
        event_result(unsafe { (self.boot.set_timer)(event.as_raw(), kind, ticks) })
    }
}

impl TplServices for DxeServices {
    fn raise_tpl(&self, tpl: Tpl) -> PreviousTpl {
        // SAFETY: The callers follow the UEFI event/TPL model on the boot processor.
        PreviousTpl::from_raw(unsafe { (self.boot.raise_tpl)(raw_tpl(tpl)) })
    }

    fn restore_tpl(&self, previous: PreviousTpl) {
        // SAFETY: previous was returned by RaiseTPL on this boot processor.
        unsafe { (self.boot.restore_tpl)(previous.as_raw()) };
    }
}

fn raw_tpl(tpl: Tpl) -> efi::Tpl {
    match tpl {
        Tpl::Application => efi::TPL_APPLICATION,
        Tpl::Callback => efi::TPL_CALLBACK,
        Tpl::Notify => efi::TPL_NOTIFY,
        Tpl::HighLevel => efi::TPL_HIGH_LEVEL,
    }
}

fn timer_ticks(duration: Duration) -> Result<u64, EventError> {
    u64::try_from(duration.as_nanos().div_ceil(100)).map_err(|_| EventError::InvalidParameter)
}

fn protocol_result(status: efi::Status) -> Result<(), ProtocolError> {
    if status.is_error() { Err(ProtocolError::from(EfiError::from(status))) } else { Ok(()) }
}

fn event_result(status: efi::Status) -> Result<(), EventError> {
    if status.is_error() { Err(EventError::from(EfiError::from(status))) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_can_release_its_last_owner_without_freeing_the_active_context() {
        let owner = Rc::new(RefCell::new(None));
        let slot = owner.clone();
        let context = Rc::new(EventContext {
            callback: RefCell::new(Some(Box::new(move |_| {
                drop(slot.borrow_mut().take());
            }))),
        });
        let weak = Rc::downgrade(&context);
        let raw = Rc::as_ptr(&context) as *mut c_void;
        *owner.borrow_mut() = Some(context);
        // SAFETY: owner retains the context until the callback drops it, just as CloseEvent does.
        unsafe { event_notify(1 as efi::Event, raw) };
        assert!(owner.borrow().is_none());
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn live_callback_remains_available_for_subsequent_reports() {
        let calls = Rc::new(Cell::new(0));
        let count = calls.clone();
        let context =
            Rc::new(EventContext { callback: RefCell::new(Some(Box::new(move |_| count.set(count.get() + 1)))) });
        let raw = Rc::as_ptr(&context) as *mut c_void;
        // SAFETY: context owns the callback throughout both invocations.
        unsafe {
            event_notify(1 as efi::Event, raw);
            event_notify(1 as efi::Event, raw);
        }
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn timer_conversion_preserves_short_delays_and_rejects_overflow() {
        assert_eq!(timer_ticks(Duration::from_nanos(1)), Ok(1));
        assert_eq!(timer_ticks(Duration::from_nanos(101)), Ok(2));
        assert_eq!(timer_ticks(Duration::from_secs(1)), Ok(10_000_000));
        assert_eq!(timer_ticks(Duration::MAX), Err(EventError::InvalidParameter));
    }
}
