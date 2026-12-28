use std::io::{self, Read};

use hal::firmware::FirmwareSlots;
use hal::Fault;

/// Reads the image to its end and keeps nothing: the simulator goes on as it is.
#[derive(Clone, Copy)]
pub struct LoggedFirmwareSlots;

impl FirmwareSlots for LoggedFirmwareSlots {
    fn install(&mut self, image: &mut dyn Read) -> Result<(), Fault> {
        let bytes = io::copy(image, &mut io::sink()).map_err(Fault::new)?;
        log::info!("firmware: {bytes} bytes received, not installed on a computer");
        Ok(())
    }

    fn confirm(&mut self) -> Result<(), Fault> {
        Ok(())
    }

    fn restart(&mut self) {
        log::info!("firmware: the clock would restart now");
    }
}
