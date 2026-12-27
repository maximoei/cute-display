use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use super::ui_state::{Current, SettingRow, SystemUiState};
use crate::app_screen::DrawWithin;
use crate::mark::Mark;
use crate::one_choice::OneChoice;

const APP: &str = "Open";

impl DrawWithin for SystemUiState {
    fn draw_within<D: DrawTarget<Color = BinaryColor>>(&self, target: &mut D, area: Rectangle) {
        let apps = self.apps.iter().map(|app| (APP, app.title, app.mark));
        let settings = self.settings.iter().map(|setting| (setting.name, current_choice(setting), setting.mark));
        let rows = self.apps.len() + self.settings.len();
        if let Some((row, (name, value, _))) = apps.chain(settings).enumerate().find(|(_, (_, _, mark))| *mark == Mark::Chosen) {
            OneChoice { name, value, row, rows }.draw(target, area);
        }
    }
}

fn current_choice(setting: &SettingRow) -> &str {
    setting.choices.iter().find(|choice| choice.current == Current::Yes).map_or("", |choice| &choice.label)
}

#[cfg(test)]
mod tests {
    use hal::display::{Frame, HEIGHT, WIDTH};
    use ui_testing::references;

    use super::*;
    use crate::system::ui_state::{AppRow, Choice};

    const AREA: Rectangle = Rectangle::new(Point::new(8, 8), Size::new(382, 224));

    const APPS: [&str; 3] = ["Alarm clock", "Weather", "Radar"];
    const SETTINGS: [&str; 2] = ["Backlight", "Reading lamp"];

    fn state_choosing(chosen: &str) -> SystemUiState {
        let mark = |name: &str| if name == chosen { Mark::Chosen } else { Mark::Plain };
        let choices = |labels: &[&str]| {
            let current = |n| if n == 1 { Current::Yes } else { Current::No };
            labels.iter().zip(0..).map(|(label, n)| Choice { label: (*label).into(), current: current(n) }).collect()
        };
        SystemUiState {
            title: "System",
            version: "2026.9.0",
            apps: APPS.map(|title| AppRow { title, mark: mark(title) }).into(),
            settings: vec![
                SettingRow { name: SETTINGS[0], mark: mark(SETTINGS[0]), choices: choices(&["5 s", "10 s", "30 s", "always"]) },
                SettingRow { name: SETTINGS[1], mark: mark(SETTINGS[1]), choices: choices(&["off", "10%", "30%", "50%", "100%"]) },
            ],
            hint: "wheel: choose   click or long: open or change   yellow: back",
        }
    }

    fn render(state: &SystemUiState) -> Frame {
        let mut frame = Frame::blank();
        state.draw_within(&mut frame, AREA);
        frame
    }

    #[test]
    fn nothing_is_drawn_outside_the_area() {
        for state in APPS.into_iter().chain(SETTINGS).map(state_choosing).chain(MANY_APPS.into_iter().map(state_with_many_apps_choosing)) {
            let chosen = state.apps.iter().find(|app| app.mark == Mark::Chosen).map_or("a setting", |app| app.title);
            let frame = render(&state);
            for x in 0..i32::from(WIDTH) {
                for y in 0..i32::from(HEIGHT) {
                    if frame.is_ink(x, y) {
                        assert!(AREA.contains(Point::new(x, y)), "{chosen} chosen: ink at ({x},{y})");
                    }
                }
            }
        }
    }

    const MANY_APPS: [&str; 7] = ["Alarm clock", "Weather", "Radar", "Zen", "Timer", "Breathe", "Ephemeris"];

    fn state_with_many_apps_choosing(chosen: &str) -> SystemUiState {
        let apps = MANY_APPS.map(|title| AppRow { title, mark: if title == chosen { Mark::Chosen } else { Mark::Plain } }).into();
        SystemUiState { apps, ..state_choosing(chosen) }
    }

    #[test]
    fn the_last_of_many_apps_chosen_looks_as_its_reference() {
        references::check(&render(&state_with_many_apps_choosing("Ephemeris")), env!("CARGO_MANIFEST_DIR"), "system-many-apps-scrolled");
    }

    #[test]
    fn many_apps_from_the_first_look_as_their_reference() {
        references::check(&render(&state_with_many_apps_choosing("Weather")), env!("CARGO_MANIFEST_DIR"), "system-many-apps");
    }

    #[test]
    fn an_app_chosen_looks_as_its_reference() {
        references::check(&render(&state_choosing("Radar")), env!("CARGO_MANIFEST_DIR"), "system-app-chosen");
    }

    #[test]
    fn a_setting_chosen_looks_as_its_reference() {
        references::check(&render(&state_choosing("Backlight")), env!("CARGO_MANIFEST_DIR"), "system-setting-chosen");
    }
}
