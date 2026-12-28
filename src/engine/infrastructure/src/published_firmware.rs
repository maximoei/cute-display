use std::io::{self, Read};

use conf_text::ConfText;
use domain::fetch::Unavailable;
use domain::firmware_update::{FirmwareRelease, FirmwareReleases};
use domain::internet::Internet;
use hal::firmware::FirmwareSlots;

/// The releases that a web server publishes: a text at a fixed address gives the newest
/// one's `version`, the address of its `image`, and its size in `bytes`.
pub struct PublishedFirmware<F> {
    newest_url: &'static str,
    internet: Box<dyn Internet>,
    slots: F,
}

impl<F: FirmwareSlots> PublishedFirmware<F> {
    pub fn new(newest_url: &'static str, internet: Box<dyn Internet>, slots: F) -> Self {
        Self { newest_url, internet, slots }
    }
}

impl<F: FirmwareSlots + Send> FirmwareReleases for PublishedFirmware<F> {
    fn newest(&mut self) -> Result<FirmwareRelease, Unavailable> {
        let text = self.internet.get(self.newest_url).inspect_err(|unavailable| log::warn!("update: {unavailable}"))?;
        release(&String::from_utf8_lossy(&text)).ok_or_else(|| Unavailable("the newest release does not read".into()))
    }

    fn install(&mut self, release: &FirmwareRelease, progress: &mut dyn FnMut(u8)) -> Result<(), Unavailable> {
        log::info!("update: installing {}", release.version);
        let slots = &mut self.slots;
        self.internet
            .fetch(&release.image_url, &mut |body| {
                let mut image = WholeImage { body, expected: release.image_bytes, received: 0, progress: &mut *progress };
                slots.install(&mut image).map_err(|fault| Unavailable(fault.to_string()))
            })
            .inspect_err(|unavailable| log::warn!("update: {unavailable}"))
    }

    fn restart(&mut self) {
        self.slots.restart();
    }
}

fn release(text: &str) -> Option<FirmwareRelease> {
    let conf = ConfText::parse(text);
    let given = |key| conf.get(key).filter(|value| !value.is_empty());
    let image_bytes = given("bytes")?.parse().ok().filter(|&bytes| bytes > 0)?;
    Some(FirmwareRelease { version: given("version")?.into(), image_url: given("image")?.into(), image_bytes })
}

/// Fails when the body is shorter or longer than expected: a connection that is cut can
/// look like the end of the body.
struct WholeImage<'a> {
    body: &'a mut dyn Read,
    expected: u64,
    received: u64,
    progress: &'a mut dyn FnMut(u8),
}

impl Read for WholeImage<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.body.read(buf)?;
        self.received += read as u64;
        let ended = read == 0 && !buf.is_empty();
        if self.received > self.expected || (ended && self.received < self.expected) {
            return Err(io::Error::other(format!("{} bytes arrived of {}", self.received, self.expected)));
        }
        (self.progress)(u8::try_from(self.received * 100 / self.expected.max(1)).unwrap_or(100));
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use domain_testing::internet::StubInternet;
    use hal_testing::firmware::StubFirmwareSlots;

    use super::*;

    const NEWEST: &str = "https://home/update.conf";

    fn published(answer: impl Into<Vec<u8>>) -> (PublishedFirmware<StubFirmwareSlots>, StubInternet, StubFirmwareSlots) {
        let (internet, slots) = (StubInternet::answering(answer), StubFirmwareSlots::default());
        (PublishedFirmware::new(NEWEST, Box::new(internet.clone()), slots.clone()), internet, slots)
    }

    fn release_of(image_bytes: u64) -> FirmwareRelease {
        FirmwareRelease { version: "2".into(), image_url: "https://home/2.bin".into(), image_bytes }
    }

    #[test]
    fn the_newest_release_is_read_at_the_fixed_address() {
        let (mut published, internet, _) = published("version = 2\nimage = https://home/2.bin\nbytes = 1982896\n");
        assert_eq!(published.newest(), Ok(release_of(1_982_896)));
        assert_eq!(internet.asked(), [NEWEST]);
    }

    #[test]
    fn a_release_that_misses_something_is_refused() {
        for text in ["", "<html>", "version = 2\nimage = https://x\n", "version = 2\nimage = https://x\nbytes = 0\n", "version =\nimage = https://x\nbytes = 9\n"] {
            assert!(published(text).0.newest().is_err(), "{text}");
        }
    }

    #[test]
    fn the_image_is_installed_with_its_progress() {
        let (mut published, internet, slots) = published([7; 100]);
        let mut seen = Vec::new();
        published.install(&release_of(100), &mut |percent| seen.push(percent)).unwrap();
        assert_eq!(slots.installed(), Some(vec![7; 100]));
        assert_eq!(internet.asked(), ["https://home/2.bin"]);
        assert!(seen.is_sorted() && seen.last() == Some(&100), "{seen:?}");
    }

    #[test]
    fn an_image_of_another_size_is_not_installed() {
        for expected in [99, 101] {
            let (mut published, _, slots) = published([7; 100]);
            assert!(published.install(&release_of(expected), &mut |_| {}).is_err());
            assert_eq!(slots.installed(), None);
        }
    }
}
