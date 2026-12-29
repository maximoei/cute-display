mod domain;
mod infrastructure;
mod ui;

use std::sync::Arc;
use std::time::Instant;

use ::domain::apps::{AppId, AppService, Services};
use ::domain::language::Translated;
use ::domain::lighting::Level;
use ::domain::time::LocalTime;
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use forecast::Weather;
use ::ui::{Installable, InstalledApp};

pub use crate::domain::alarm_clock::{
    AlarmClock, AlarmSchedule, AlarmSettings, AlarmSettingsStore, AlarmState, Ringer, Ringtone, Volume, RING_FOR, SNOOZE,
};
pub use crate::domain::wake_up_light::WakeUpLight;
pub use crate::ui::screen::AlarmScreen;

use crate::domain::home_link::HomeLink;
use crate::domain::morning_update::MorningUpdate;
use crate::infrastructure::alarm_file::AlarmFile;
use crate::infrastructure::home_webhook::HomeWebhook;
use crate::infrastructure::prepared_update::{PreparedUpdate, UpdateConf};
use crate::infrastructure::sound_ringer::SoundRinger;
use crate::infrastructure::update_player::SoundUpdatePlayer;

pub const ID: AppId = AppId::new("alarm");

pub const fn app<D: DrawTarget<Color = BinaryColor>>() -> Installable<D> {
    Installable { id: ID, title: Translated { english: "Alarm clock", dutch: "Wekker" }, install: install::<D> }
}

fn install<D: DrawTarget<Color = BinaryColor>>(services: &dyn Services) -> InstalledApp<D> {
    let store = AlarmFile::new(services.files());
    let ringer = SoundRinger::new(services.sound(), services.files());
    let alarm = AlarmClock::new(Box::new(store), Box::new(ringer), services.foreground());
    let weather = Weather::from_open_meteo(services);
    let update = morning_update(services, alarm.update_volume());
    let home = HomeWebhook::from_conf(services.files().as_ref(), services.internet()).map(|home| HomeLink::new(alarm.clone(), Box::new(home)));
    let screen = AlarmScreen::new(alarm.clone(), services.clock(), weather.clone()).with_morning_update(update.clone());
    InstalledApp { service: Arc::new(AlarmWithForecast { alarm, weather, update, home }), screen: Box::new(screen) }
}

/// `None` unless the card says where the update comes from.
fn morning_update(services: &dyn Services, chosen: Option<Volume>) -> Option<MorningUpdate> {
    let conf = UpdateConf::read(services.files().as_ref())?;
    let player = SoundUpdatePlayer::new(services.sound(), services.files());
    let volume = chosen.unwrap_or(conf.volume);
    let source = PreparedUpdate::new(conf, services.internet(), services.files());
    Some(MorningUpdate::new(Box::new(source), Box::new(player), volume))
}

struct AlarmWithForecast {
    alarm: AlarmClock,
    weather: Weather,
    update: Option<MorningUpdate>,
    home: Option<Arc<HomeLink>>,
}

impl AppService for AlarmWithForecast {
    fn tick(&self, now: Instant, local: Option<LocalTime>) {
        if let Some(local) = local {
            self.alarm.tick(local);
            let woken = self.alarm.take_woken();
            if let Some(home) = &self.home {
                home.has_time();
            }
            if let Some(update) = &self.update {
                update.tick(now, local, self.alarm.next_alarm(), woken);
            }
        }
    }

    fn fetch_due(&self, now: Instant) -> bool {
        self.weather.fetch_due(now)
            || self.home.as_ref().is_some_and(|home| home.fetch_due(now))
            || self.update.as_ref().is_some_and(|update| update.fetch_due(now))
    }

    fn fetch(&self, now: Instant) {
        if let Some(update) = &self.update {
            update.fetch(now);
        }
        if let Some(home) = &self.home {
            home.fetch(now);
        }
        self.weather.fetch(now);
    }

    fn light(&self) -> Level {
        self.alarm.light()
    }

    fn has_to_keep_running(&self) -> bool {
        self.alarm.rings_soon()
    }
}
