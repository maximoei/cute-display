use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use ui::clock_face::TIME;
use ui::mark::Mark;
use ui::minimal_page::{write_line_below, write_name};
use ui::one_choice::OneChoice;

use super::clock_time;
use super::ui_state::{SettingsPage, ZenPage, ZenUiState};

/// The time between the sound and the session, or only the chosen row of the settings.
pub fn draw<D: DrawTarget<Color = BinaryColor>>(state: &ZenUiState, target: &mut D, area: Rectangle) {
    match state {
        ZenUiState::Zen(page) => draw_zen(page, target, area),
        ZenUiState::Settings(page) => draw_settings(page, target, area),
    }
}

fn draw_zen<D: DrawTarget<Color = BinaryColor>>(page: &ZenPage, target: &mut D, area: Rectangle) {
    write_name(target, &page.sound, area);
    TIME.draw_centred(target, &page.time.map_or_else(|| "--:--".into(), clock_time), area.center());
    if let Some(session) = &page.short_session {
        write_line_below(target, session, area);
    }
}

fn draw_settings<D: DrawTarget<Color = BinaryColor>>(page: &SettingsPage, target: &mut D, area: Rectangle) {
    if let Some((row, chosen)) = page.rows.iter().enumerate().find(|(_, row)| row.mark == Mark::Chosen) {
        OneChoice { name: chosen.name, value: &chosen.value, row, rows: page.rows.len() }.draw(target, area);
    }
}

#[cfg(test)]
mod tests {
    use domain::sound::Volume;
    use domain::time::TimeOfDay;
    use hal::display::{Frame, HEIGHT, WIDTH};
    use ui_testing::references;

    use super::*;
    use crate::ui::screen::ui_state::SettingRow;

    const AREA: Rectangle = Rectangle::new(Point::new(8, 8), Size::new(382, 224));

    fn session(sound: &str, short_session: Option<&str>) -> ZenUiState {
        ZenUiState::Zen(ZenPage {
            time: TimeOfDay::new(22, 47),
            sound: sound.into(),
            session: "7 h 13 min left".into(),
            short_session: short_session.map(str::to_owned),
            volume: Some(Volume::percent(30)),
            hint: "",
        })
    }

    fn settings(length: &str) -> ZenUiState {
        let row = |name, value: &str, mark| SettingRow { name, value: value.into(), mark };
        ZenUiState::Settings(SettingsPage {
            title: "Zen settings",
            rows: [row("Start", "22:30", Mark::Plain), row("Length", length, Mark::Chosen), row("Sound", "528hz calmness", Mark::Plain)],
            hint: "",
        })
    }

    fn render(state: &ZenUiState) -> Frame {
        let mut frame = Frame::blank();
        draw(state, &mut frame, AREA);
        frame
    }

    #[test]
    fn nothing_is_drawn_outside_the_area() {
        for state in [session("Norwegian fjell", Some("Dagelijks om 22:30")), session("A recording with a name far too long for one line", None), settings("[8 h]")] {
            let frame = render(&state);
            for point in Rectangle::new(Point::zero(), Size::new(WIDTH.into(), HEIGHT.into())).points() {
                assert!(!frame.is_ink(point.x, point.y) || AREA.contains(point), "{state:?}: ink at {point}");
            }
        }
    }

    #[test]
    fn a_session_looks_as_its_reference() {
        references::check(&render(&session("Norwegian fjell", Some("7 h 13 min left"))), env!("CARGO_MANIFEST_DIR"), "zen-minimal");
    }

    #[test]
    fn the_settings_look_as_their_reference() {
        references::check(&render(&settings("[8 h]")), env!("CARGO_MANIFEST_DIR"), "settings-minimal");
    }
}
