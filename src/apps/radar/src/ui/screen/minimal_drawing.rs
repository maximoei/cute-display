use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, PrimitiveStyle, Rectangle, Triangle};
use ui::clock_face::LINE;
use ui::text::{self, HINT};

use super::ui_state::{FromPlace, RadarUiState};
use crate::ui::radar_view::{aircraft_triangle, Scope};

const SCOPE_STROKE: u32 = 3;
const HOME_DIAMETER: u32 = 7;
const AIRCRAFT_LENGTH: i32 = 17;
const TRACKLESS_AIRCRAFT_DIAMETER: u32 = 9;
const TROUBLE_WIDTH: u32 = 78;

/// The aircraft around the place, without their names or the airports.
pub fn draw<D: DrawTarget<Color = BinaryColor>>(state: &RadarUiState, target: &mut D, area: Rectangle) {
    let radius = (area.size.height as i32 - 1) / 2;
    let scope = Scope { center: area.center(), radius_px: radius, range_km: f64::from(state.range_km) };
    draw_scope(target, &scope, state);

    let bottom = area.top_left.y + area.size.height as i32;
    let range = format!("{} km", state.range_km);
    LINE.draw_centred(target, &range, Point::new(area.top_left.x + LINE.width(&range) as i32 / 2, bottom - LINE.height as i32 / 2));
    let credit_width = text::width(state.credit, &HINT);
    let credit_at = Point::new(area.top_left.x + area.size.width as i32 - credit_width as i32, bottom - HINT.character_size.height as i32);
    text::write(target, state.credit, credit_at, credit_width, &HINT);
    if let Some(trouble) = &state.trouble {
        draw_trouble(target, trouble, area.top_left);
    }
}

fn draw_scope<D: DrawTarget<Color = BinaryColor>>(target: &mut D, scope: &Scope, state: &RadarUiState) {
    let ink = PrimitiveStyle::with_fill(BinaryColor::On);
    let edge = (2 * scope.radius_px + 1) as u32 - SCOPE_STROKE;
    let _ = Circle::with_center(scope.center, edge).into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, SCOPE_STROKE)).draw(target);
    let _ = Circle::with_center(scope.center, HOME_DIAMETER).into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1)).draw(target);
    // Whole aircraft stay inside the circle.
    let inner = Scope { radius_px: scope.radius_px - AIRCRAFT_LENGTH / 2 - SCOPE_STROKE as i32, ..*scope };
    for aircraft in &state.aircraft {
        let FromPlace { east_km, north_km } = aircraft.from_place;
        match (inner.locate(east_km, north_km), aircraft.track_degrees) {
            (Some(at), Some(track)) => {
                let [nose, left, right] = aircraft_triangle(at, track, AIRCRAFT_LENGTH);
                let _ = Triangle::new(nose, left, right).into_styled(ink).draw(target);
            }
            (Some(at), None) => {
                let _ = Circle::with_center(at, TRACKLESS_AIRCRAFT_DIAMETER).into_styled(ink).draw(target);
            }
            (None, _) => {}
        }
    }
}

/// In the corner that the circle leaves free.
fn draw_trouble<D: DrawTarget<Color = BinaryColor>>(target: &mut D, trouble: &str, top_left: Point) {
    for (n, line) in (0..).zip(text::wrap(trouble, text::chars_across(TROUBLE_WIDTH, &HINT))) {
        text::write(target, &line, top_left + Point::new(0, n * HINT.character_size.height as i32), TROUBLE_WIDTH, &HINT);
    }
}

#[cfg(test)]
mod tests {
    use domain::language::Language;
    use hal::display::{Frame, HEIGHT, WIDTH};
    use ui_testing::references;

    use super::*;
    use crate::ui::screen::AircraftMark;

    const AREA: Rectangle = Rectangle::new(Point::new(8, 8), Size::new(382, 224));

    fn plane(east_km: f64, north_km: f64, track_degrees: Option<f32>) -> AircraftMark {
        AircraftMark { from_place: FromPlace { east_km, north_km }, track_degrees, label: Some("XA".into()) }
    }

    fn state(aircraft: Vec<AircraftMark>, trouble: Option<&str>) -> RadarUiState {
        RadarUiState {
            language: Language::English,
            title: "Notre-Dame".into(),
            range_km: 25,
            airports: vec![],
            nearest: vec![],
            aircraft,
            trouble: trouble.map(str::to_owned),
            hints: ["wheel: range", "long: update"],
            credit: "data: adsb.fi",
        }
    }

    fn some_planes() -> Vec<AircraftMark> {
        vec![plane(8.0, 8.0, Some(45.0)), plane(-10.0, 3.0, None), plane(4.0, -14.0, Some(280.0)), plane(-13.0, 19.0, Some(150.0))]
    }

    fn render(state: &RadarUiState) -> Frame {
        let mut frame = Frame::blank();
        draw(state, &mut frame, AREA);
        frame
    }

    #[test]
    fn nothing_is_drawn_outside_the_area() {
        for state in [state(some_planes(), Some("offline: no Wi-Fi: put wifi.conf")), RadarUiState { range_km: 100, ..state(vec![], None) }] {
            let frame = render(&state);
            for point in Rectangle::new(Point::zero(), Size::new(WIDTH.into(), HEIGHT.into())).points() {
                assert!(!frame.is_ink(point.x, point.y) || AREA.contains(point), "{state:?}: ink at {point}");
            }
        }
    }

    #[test]
    fn the_source_is_credited() {
        let credited = render(&state(vec![], None));
        let uncredited = render(&RadarUiState { credit: "", ..state(vec![], None) });
        assert!(credited != uncredited);
    }

    #[test]
    fn it_looks_as_its_reference() {
        references::check(&render(&state(some_planes(), None)), env!("CARGO_MANIFEST_DIR"), "radar-minimal");
    }

    #[test]
    fn trouble_looks_as_its_reference() {
        references::check(&render(&state(vec![], Some("offline: no Wi-Fi: put wifi.conf"))), env!("CARGO_MANIFEST_DIR"), "trouble-minimal");
    }
}
