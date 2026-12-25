//! A model of the part of the GAMING A16 3VH DSDT that nogimate uses, for
//! tests and for running the window off Windows. Fields have the widths the
//! DSDT gives them, so a value that does not fit is cut as the EC would.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};

use crate::firmware::{Firmware, FirmwareError, Getter, Setter};

/// Firmware that keeps its fields in memory.
#[derive(Debug, Default)]
pub struct SimFirmware {
    fields: RefCell<HashMap<Getter, u32>>,
    writes: RefCell<Vec<(Setter, u8)>>,
    ignored: RefCell<HashSet<Setter>>,
    failing: RefCell<HashSet<Setter>>,
    missing: RefCell<HashSet<Getter>>,
    delay: Cell<u32>,
    pending: RefCell<VecDeque<(u32, Getter, u32)>>,
}

impl SimFirmware {
    /// Firmware as after a cold start, with the power adapter connected.
    #[must_use]
    pub fn new() -> Self {
        let firmware = Self::default();
        *firmware.fields.borrow_mut() = HashMap::from([
            (Getter::QuietFan, 0),
            (Getter::ChargePolicy, 0),
            (Getter::ChargeStop, 100),
            (Getter::StepFan, 0),
            (Getter::FixedFan, 0),
            (Getter::AutoFan, 0),
            (Getter::UsbCPower, 0),
            (Getter::CpuTemperature, 58),
            (Getter::CpuFan, 2173),
            (Getter::GpuFan, 2307),
            (Getter::NextGpuMode, 0),
        ]);
        firmware
    }

    /// Every write that reached the firmware, in order.
    #[must_use]
    pub fn writes(&self) -> Vec<(Setter, u8)> {
        self.writes.borrow().clone()
    }

    /// Sets a field from the outside, as the EC does.
    pub fn put(&self, getter: Getter, value: u32) {
        self.fields.borrow_mut().insert(getter, value);
    }

    /// Accepts writes through `setter` and drops them.
    pub fn ignore_writes(&self, setter: Setter) {
        self.ignored.borrow_mut().insert(setter);
    }

    /// Makes every call to `setter` fail.
    pub fn fail(&self, setter: Setter) {
        self.failing.borrow_mut().insert(setter);
    }

    /// Lets `setter` work again.
    pub fn repair(&self, setter: Setter) {
        self.failing.borrow_mut().remove(&setter);
    }

    /// Removes a getter, as in GiMATE's class definitions.
    pub fn remove(&self, getter: Getter) {
        self.missing.borrow_mut().insert(getter);
    }

    /// Makes each write readable only after `settles` waits.
    pub fn delay_writes(&self, settles: u32) {
        self.delay.set(settles);
    }

    fn deliver(&self) {
        let mut pending = self.pending.borrow_mut();
        while let Some((0, getter, value)) = pending.front().copied() {
            self.put(getter, value);
            pending.pop_front();
        }
    }
}

impl Firmware for SimFirmware {
    fn get(&self, getter: Getter) -> Result<u32, FirmwareError> {
        if self.missing.borrow().contains(&getter) {
            return Err(FirmwareError::Missing(getter.method()));
        }
        self.fields
            .borrow()
            .get(&getter)
            .copied()
            .ok_or(FirmwareError::Missing(getter.method()))
    }

    fn set(&self, setter: Setter, value: u8) -> Result<(), FirmwareError> {
        if self.failing.borrow().contains(&setter) {
            return Err(FirmwareError::Call {
                method: setter.method(),
                detail: "simulated failure".to_owned(),
            });
        }
        self.writes.borrow_mut().push((setter, value));
        if self.ignored.borrow().contains(&setter) {
            return Ok(());
        }
        let mask = match setter {
            Setter::ChargePolicy => 0x0F,
            Setter::ChargeStop | Setter::PowerMode => 0xFF,
            Setter::QuietFan | Setter::StepFan | Setter::FixedFan | Setter::AutoFan => 0x01,
        };
        if let Some(getter) = setter.getter() {
            self.pending.borrow_mut().push_back((
                self.delay.get(),
                getter,
                u32::from(value & mask),
            ));
            self.deliver();
        }
        Ok(())
    }

    fn settle(&self) {
        for entry in self.pending.borrow_mut().iter_mut() {
            entry.0 = entry.0.saturating_sub(1);
        }
        self.deliver();
    }
}
