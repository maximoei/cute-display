//! The OTA slots, `app0` and `app1`. The one that does not run is overwritten, whatever it
//! holds. `factory` is never written.
//!
//! A new firmware is unverified until it is confirmed. A bootloader with rollback goes back
//! by itself when an unverified firmware restarts. The clock keeps Habity's bootloader,
//! which may not do that, so the new firmware also does it itself, after a crash.

use std::io::Read;

use esp_idf_svc::hal::delay::FreeRtos;
use esp_idf_svc::hal::reset;
use esp_idf_svc::ota::{EspOta, SlotState};
use esp_idf_svc::sys::{
    esp_reset_reason, esp_reset_reason_t_ESP_RST_INT_WDT, esp_reset_reason_t_ESP_RST_PANIC, esp_reset_reason_t_ESP_RST_TASK_WDT,
    esp_reset_reason_t_ESP_RST_WDT, OTA_WITH_SEQUENTIAL_WRITES,
};
use hal::firmware::FirmwareSlots;
use hal::Fault;

use crate::or_fault::OrFault;

const CHUNK_BYTES: usize = 4 * 1024;
/// The screen shows that the device restarts, and files being written are finished.
const BEFORE_RESTART_MS: u32 = 2000;

#[derive(Clone, Copy)]
pub struct EspFirmwareSlots;

impl FirmwareSlots for EspFirmwareSlots {
    fn install(&mut self, image: &mut dyn Read) -> Result<(), Fault> {
        let mut ota = EspOta::new().or_fault("firmware slots")?;
        // Erasing the whole slot first would keep the server waiting for many seconds.
        let mut update = ota.initiate_update_with_known_size(OTA_WITH_SEQUENTIAL_WRITES as usize).or_fault("opening the slot")?;
        let mut chunk = vec![0; CHUNK_BYTES];
        loop {
            let read = image.read(&mut chunk).or_fault("receiving the firmware")?;
            match chunk.get(..read) {
                None | Some([]) => break,
                Some(received) => update.write(received).or_fault("writing the firmware")?,
            }
        }
        update.complete().or_fault("checking the firmware")
    }

    fn confirm(&mut self) -> Result<(), Fault> {
        if !is_unverified()? {
            return Ok(());
        }
        EspOta::new().or_fault("firmware slots")?.mark_running_slot_valid().or_fault("keeping the new firmware")?;
        log::info!("firmware: the new version works, it is kept");
        Ok(())
    }

    fn restart(&mut self) {
        FreeRtos::delay_ms(BEFORE_RESTART_MS);
        reset::restart();
    }
}

pub fn go_back_if_it_crashed() {
    // SAFETY: reads what the chip recorded at its reset, nothing else.
    let reason = unsafe { esp_reset_reason() };
    let crashes = [
        esp_reset_reason_t_ESP_RST_PANIC,
        esp_reset_reason_t_ESP_RST_INT_WDT,
        esp_reset_reason_t_ESP_RST_TASK_WDT,
        esp_reset_reason_t_ESP_RST_WDT,
    ];
    if crashes.contains(&reason) {
        go_back("it crashed");
    }
}

/// Starts the previous firmware again, if this one is new and not confirmed. Returns if it
/// is confirmed, or if there is no other to start.
pub fn go_back(why: &str) {
    match is_unverified() {
        Ok(false) => {}
        Ok(true) => {
            log::error!("firmware: {why}; going back to the previous version");
            if let Ok(mut ota) = EspOta::new() {
                log::error!("firmware: cannot go back: {}", ota.mark_running_slot_invalid_and_reboot());
            }
        }
        Err(fault) => log::warn!("firmware: {fault}"),
    }
}

fn is_unverified() -> Result<bool, Fault> {
    let running = EspOta::new().or_fault("firmware slots")?.get_running_slot().or_fault("the running slot")?;
    Ok(running.state == SlotState::Unverified)
}
