use std::io::Read;

use crate::Fault;

/// The flash slots that hold a firmware each. One of them holds the firmware that runs.
pub trait FirmwareSlots {
    /// Writes `image` into the slot that does not run, up to the end of the reader, checks
    /// it, and makes it the one that starts next. After a fault, the device still starts
    /// the firmware that runs now.
    fn install(&mut self, image: &mut dyn Read) -> Result<(), Fault>;

    /// Says that the firmware that runs works. Until then, the device can go back to the
    /// previous one by itself.
    fn confirm(&mut self) -> Result<(), Fault>;

    /// On the device, this does not return.
    fn restart(&mut self);
}
