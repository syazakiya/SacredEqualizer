//! MMDevice callbacks may run on arbitrary threads. Queue identities only;
//! all device queries, profile checks and teardown happen on the UI thread.
use std::sync::mpsc::{self, Receiver, Sender};
use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::*,
        System::Com::{CLSCTX_ALL, CoCreateInstance},
    },
    core::{PCWSTR, Result, implement},
};

enum Change {
    Default(String),
    Lost(String),
    Refresh,
}

#[implement(IMMNotificationClient)]
struct Listener {
    tx: Sender<Change>,
    ctx: egui::Context,
}
impl Listener_Impl {
    fn signal(&self, event: Change) -> Result<()> {
        if self.tx.send(event).is_ok() {
            self.ctx.request_repaint();
        }
        Ok(())
    }
}

fn id(raw: &PCWSTR) -> String {
    if raw.is_null() {
        String::new()
    } else {
        unsafe { raw.to_string() }.unwrap_or_default()
    }
}

impl IMMNotificationClient_Impl for Listener_Impl {
    fn OnDeviceStateChanged(&self, device: &PCWSTR, state: DEVICE_STATE) -> Result<()> {
        self.signal(if state == DEVICE_STATE_ACTIVE {
            Change::Refresh
        } else {
            Change::Lost(id(device))
        })
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        self.signal(Change::Refresh)
    }
    fn OnDeviceRemoved(&self, device: &PCWSTR) -> Result<()> {
        self.signal(Change::Lost(id(device)))
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, device: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            self.signal(Change::Default(id(device)))
        } else {
            Ok(())
        }
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, key: &PROPERTYKEY) -> Result<()> {
        if key.fmtid == windows::core::GUID::from_u128(0x1da5d803_d492_4edd_8c23_e0c0ffee7f0e)
            || key.fmtid == windows::core::GUID::from_u128(0xd04e05a6_594b_4fb6_a80d_01af5eed7d1d)
        {
            self.signal(Change::Refresh)?;
        }
        Ok(())
    }
}

pub struct Watch {
    devices: IMMDeviceEnumerator,
    listener: IMMNotificationClient,
    rx: Receiver<Change>,
}

#[derive(Default)]
pub struct Events {
    pub refresh: bool,
    pub default_changed: bool,
    pub lost: bool,
}

impl Events {
    fn record(&mut self, event: Change, default: &str, selected: &str) {
        self.refresh = true;
        match event {
            Change::Default(id) => self.default_changed |= !default.eq_ignore_ascii_case(&id),
            Change::Lost(id) => {
                self.lost |= !selected.is_empty() && selected.eq_ignore_ascii_case(&id);
                self.default_changed |= !default.is_empty() && default.eq_ignore_ascii_case(&id);
            }
            Change::Refresh => (),
        }
    }
}

impl Watch {
    pub fn new(ctx: egui::Context) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let listener: IMMNotificationClient = Listener { tx, ctx }.into();
        let devices: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        unsafe {
            devices.RegisterEndpointNotificationCallback(&listener)?;
        }
        Ok(Self {
            devices,
            listener,
            rx,
        })
    }
    pub fn take(&self, default: &str, selected: &str) -> Events {
        let mut events = Events::default();
        for event in self.rx.try_iter() {
            events.record(event, default, selected);
        }
        events
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            let _ = self
                .devices
                .UnregisterEndpointNotificationCallback(&self.listener);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_round_trip_is_not_lost_between_frames() {
        let mut e = Events::default();
        for next in ["B", "A"] {
            e.record(Change::Default(next.into()), "A", "USB");
        }
        assert!(e.refresh && e.default_changed && !e.lost);
        e.record(Change::Lost("usb".into()), "A", "USB");
        e.record(Change::Refresh, "A", "USB");
        assert!(e.lost);
    }
}
