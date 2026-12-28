//! An update is asked for by a person, in two steps: look for a release, then install it.
//! The controls ask, on [`FirmwareUpdate`]; the network thread does the work, on
//! [`FirmwareUpdater`].

use std::sync::{Arc, Mutex, MutexGuard};

use crate::fetch::Unavailable;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirmwareRelease {
    pub version: String,
    pub image_url: String,
    pub image_bytes: u64,
}

pub trait FirmwareReleases: Send {
    fn newest(&mut self) -> Result<FirmwareRelease, Unavailable>;
    /// `progress` receives the percentage written so far. After a failure, the device still
    /// starts the firmware that runs now.
    fn install(&mut self, release: &FirmwareRelease, progress: &mut dyn FnMut(u8)) -> Result<(), Unavailable>;
    fn restart(&mut self);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateState {
    NotAsked,
    Checking,
    UpToDate,
    Available,
    /// An app has to keep running now, for example because an alarm rings soon.
    NotNow,
    Installing { percent: u8 },
    Restarting,
    Failed(Unavailable),
}

struct Inner {
    state: UpdateState,
    offered: Option<FirmwareRelease>,
}

#[derive(Clone)]
pub struct FirmwareUpdate(Arc<Mutex<Inner>>);

impl Default for FirmwareUpdate {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Inner { state: UpdateState::NotAsked, offered: None })))
    }
}

impl FirmwareUpdate {
    pub fn state(&self) -> UpdateState {
        self.lock().state.clone()
    }

    pub fn ask_for_next_step(&self) {
        let mut inner = self.lock();
        match inner.state {
            UpdateState::NotAsked | UpdateState::UpToDate | UpdateState::Failed(_) => inner.state = UpdateState::Checking,
            UpdateState::Available | UpdateState::NotNow => inner.state = UpdateState::Installing { percent: 0 },
            UpdateState::Checking | UpdateState::Installing { .. } | UpdateState::Restarting => {}
        }
    }

    /// An answer is only true for a while: later, the question has to be asked again.
    pub fn forget_answer(&self) {
        let mut inner = self.lock();
        if matches!(inner.state, UpdateState::UpToDate | UpdateState::Available | UpdateState::NotNow | UpdateState::Failed(_)) {
            inner.state = UpdateState::NotAsked;
        }
    }

    fn enter(&self, state: UpdateState) {
        self.lock().state = state;
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub struct FirmwareUpdater {
    update: FirmwareUpdate,
    releases: Box<dyn FirmwareReleases>,
    running_version: &'static str,
}

impl FirmwareUpdater {
    pub fn new(update: FirmwareUpdate, releases: Box<dyn FirmwareReleases>, running_version: &'static str) -> Self {
        Self { update, releases, running_version }
    }

    /// Does the step that was asked for, if any, and returns once it is done.
    pub fn do_what_was_asked(&mut self, can_restart: impl Fn() -> bool) {
        let state = self.update.state();
        match state {
            UpdateState::Checking => self.check(),
            UpdateState::Installing { .. } if can_restart() => self.install(),
            UpdateState::Installing { .. } => self.update.enter(UpdateState::NotNow),
            _ => {}
        }
    }

    fn check(&mut self) {
        let newest = self.releases.newest();
        let mut inner = self.update.lock();
        inner.state = match newest {
            Ok(release) if release.version == self.running_version => UpdateState::UpToDate,
            Ok(release) => {
                inner.offered = Some(release);
                UpdateState::Available
            }
            Err(unavailable) => UpdateState::Failed(unavailable),
        };
    }

    fn install(&mut self) {
        let Some(release) = self.update.lock().offered.clone() else {
            self.update.enter(UpdateState::NotAsked);
            return;
        };
        let update = &self.update;
        match self.releases.install(&release, &mut |percent| update.enter(UpdateState::Installing { percent })) {
            Ok(()) => {
                self.update.enter(UpdateState::Restarting);
                self.releases.restart();
            }
            Err(unavailable) => self.update.enter(UpdateState::Failed(unavailable)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct StubFirmwareReleases {
        newest: Result<&'static str, Unavailable>,
        installs: Result<(), Unavailable>,
        done: Arc<Mutex<Vec<String>>>,
    }

    impl StubFirmwareReleases {
        fn with(newest: &'static str) -> Self {
            Self { newest: Ok(newest), installs: Ok(()), done: Arc::default() }
        }

        fn done(&self) -> Vec<String> {
            self.done.lock().unwrap().clone()
        }
    }

    impl FirmwareReleases for StubFirmwareReleases {
        fn newest(&mut self) -> Result<FirmwareRelease, Unavailable> {
            let version = self.newest.clone()?.to_owned();
            Ok(FirmwareRelease { version, image_url: "https://image".into(), image_bytes: 4 })
        }

        fn install(&mut self, release: &FirmwareRelease, progress: &mut dyn FnMut(u8)) -> Result<(), Unavailable> {
            progress(50);
            self.done.lock().unwrap().push(format!("install {}", release.version));
            self.installs.clone()
        }

        fn restart(&mut self) {
            self.done.lock().unwrap().push("restart".into());
        }
    }

    fn updating_from(releases: &StubFirmwareReleases) -> (FirmwareUpdate, FirmwareUpdater) {
        let update = FirmwareUpdate::default();
        (update.clone(), FirmwareUpdater::new(update, Box::new(releases.clone()), "1"))
    }

    fn step(update: &FirmwareUpdate, updater: &mut FirmwareUpdater, can_restart: bool) -> UpdateState {
        update.ask_for_next_step();
        updater.do_what_was_asked(|| can_restart);
        update.state()
    }

    #[test]
    fn nothing_happens_until_a_person_asks() {
        let releases = StubFirmwareReleases::with("2");
        let (update, mut updater) = updating_from(&releases);
        updater.do_what_was_asked(|| true);
        assert_eq!(update.state(), UpdateState::NotAsked);
        assert_eq!(step(&update, &mut updater, true), UpdateState::Available);
        updater.do_what_was_asked(|| true);
        assert_eq!(update.state(), UpdateState::Available, "found, and not installed");
        assert!(releases.done().is_empty());
    }

    #[test]
    fn a_release_is_installed_then_the_device_restarts() {
        let releases = StubFirmwareReleases::with("2");
        let (update, mut updater) = updating_from(&releases);
        step(&update, &mut updater, true);
        assert_eq!(step(&update, &mut updater, true), UpdateState::Restarting);
        assert_eq!(releases.done(), ["install 2", "restart"]);
    }

    #[test]
    fn the_running_version_is_not_offered() {
        let (update, mut updater) = updating_from(&StubFirmwareReleases::with("1"));
        assert_eq!(step(&update, &mut updater, true), UpdateState::UpToDate);
    }

    #[test]
    fn while_an_app_has_to_keep_running_nothing_is_installed_and_it_can_be_asked_again() {
        let releases = StubFirmwareReleases::with("2");
        let (update, mut updater) = updating_from(&releases);
        step(&update, &mut updater, false);
        assert_eq!(step(&update, &mut updater, false), UpdateState::NotNow);
        assert!(releases.done().is_empty());
        assert_eq!(step(&update, &mut updater, true), UpdateState::Restarting);
    }

    #[test]
    fn a_failed_install_does_not_restart_and_looks_again_when_asked() {
        let releases = StubFirmwareReleases { installs: Err(Unavailable("cut".into())), ..StubFirmwareReleases::with("2") };
        let (update, mut updater) = updating_from(&releases);
        step(&update, &mut updater, true);
        assert_eq!(step(&update, &mut updater, true), UpdateState::Failed(Unavailable("cut".into())));
        assert_eq!(releases.done(), ["install 2"]);
        assert_eq!(step(&update, &mut updater, true), UpdateState::Available);
    }

    #[test]
    fn an_answer_can_be_forgotten_but_not_work_in_progress() {
        let offline = StubFirmwareReleases { newest: Err(Unavailable("no Wi-Fi".into())), ..StubFirmwareReleases::with("2") };
        let (update, mut updater) = updating_from(&offline);
        update.ask_for_next_step();
        update.forget_answer();
        assert_eq!(update.state(), UpdateState::Checking);
        updater.do_what_was_asked(|| true);
        assert_eq!(update.state(), UpdateState::Failed(Unavailable("no Wi-Fi".into())));
        update.forget_answer();
        assert_eq!(update.state(), UpdateState::NotAsked);
    }
}
