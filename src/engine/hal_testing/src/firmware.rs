use std::io::Read;
use std::sync::{Arc, Mutex};

use hal::firmware::FirmwareSlots;
use hal::Fault;

use crate::shared::lock;

/// Records what it was told. Restarting it does nothing else.
#[derive(Clone, Default)]
pub struct StubFirmwareSlots(Arc<Mutex<Slots>>);

#[derive(Default)]
struct Slots {
    installed: Option<Vec<u8>>,
    confirmed: bool,
    restarts: usize,
}

impl StubFirmwareSlots {
    pub fn installed(&self) -> Option<Vec<u8>> {
        lock(&self.0).installed.clone()
    }

    pub fn is_confirmed(&self) -> bool {
        lock(&self.0).confirmed
    }

    pub fn restarts(&self) -> usize {
        lock(&self.0).restarts
    }
}

impl FirmwareSlots for StubFirmwareSlots {
    fn install(&mut self, image: &mut dyn Read) -> Result<(), Fault> {
        let mut written = Vec::new();
        image.read_to_end(&mut written).map_err(Fault::new)?;
        lock(&self.0).installed = Some(written);
        Ok(())
    }

    fn confirm(&mut self) -> Result<(), Fault> {
        lock(&self.0).confirmed = true;
        Ok(())
    }

    fn restart(&mut self) {
        lock(&self.0).restarts += 1;
    }
}
