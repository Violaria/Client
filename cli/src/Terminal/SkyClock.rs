//! Shows the sky clock where there is no conversation: at the top of the
//! lobby and at the top of the pane of a Session without messages.
use super::Controller::App;
use crate::{
    Canvas::Colour,
    Present::Depth,
    Sky::{
        Ephemeris::Moment,
        Scene::{self, Picture},
        StageRendering::{self, Stage},
    },
};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
};
use std::time::{SystemTime, UNIX_EPOCH};

/// The smallest area that shows a picture, and the largest picture.
const COLUMNS_LEAST: u16 = 40;
pub(super) const ROWS_LEAST: u16 = 8;
const COLUMNS_MOST: u16 = 200;
const SKY_ROWS_MOST: u16 = 30;
/// Rows of sky for each column of width.
const ROWS_BY_COLUMNS: f64 = 0.15;
/// The line under the sky: the horizon.
const LINES_UNDER: u16 = 1;
/// Pictures kept at once: one for each pane size in sight.
const KEPT_MOST: usize = 8;
/// Seconds between pictures where the light is not fine: the sky moves a
/// quarter of a degree in a minute, less than a dot.
const COARSE_STEP: i64 = 60;

/// The pictures of the current second, by the size they were drawn for.
#[derive(Default)]
pub struct Kept {
    second: i64,
    pictures: Vec<((usize, usize), Picture)>,
}
/// The system clock in seconds since the Unix epoch; a clock set before the
/// epoch reads as negative.
pub fn systemClock() -> Moment {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(since) => since.as_secs_f64(),
        Err(before) => -before.duration().as_secs_f64(),
    }
}
/// Set in the low-light palette only. Stage inks keep their palette entries,
/// whereas the air itself uses quieter shades to keep the warm edge narrow.
fn lowLightTone(glyph: char, fore: Colour, ground: Colour, staged: bool) -> (Color, Color) {
    let stageColour =
        |colour| StageRendering::accentEntry(colour).unwrap_or_else(|| Scene::lowSkyEntry(colour));
    let ink = if staged {
        stageColour(fore)
    } else if matches!(glyph, ' ' | '▀' | '▄') {
        Scene::lowSkyEntry(fore)
    } else {
        match StageRendering::entry(fore) {
            221 => 223,
            179 => 180,
            230 => 230,
            255 => 254,
            _ => Scene::lowSkyEntry(fore),
        }
    };
    let ground = if staged {
        stageColour(ground)
    } else {
        Scene::lowSkyEntry(ground)
    };
    (
        Color::Indexed(if glyph == '▁' { 249 } else { ink }),
        Color::Indexed(ground),
    )
}

/// Where the picture goes in an area: at its top, as wide as the area allows,
/// as high as its width asks for. None when the area is too small.
fn place(area: Rect) -> Option<Rect> {
    if area.width < COLUMNS_LEAST || area.height < ROWS_LEAST {
        return None;
    }
    let width = area.width.min(COLUMNS_MOST);
    let sky = ((f64::from(width) * ROWS_BY_COLUMNS).round() as u16)
        .min(SKY_ROWS_MOST)
        .min(area.height - LINES_UNDER);
    let height = sky + LINES_UNDER;
    Some(Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y,
        width,
        height,
    })
}
/// Paints the kept picture of the sky with its stars twinkling, and the
/// stage of this moment in front of it.
fn paint(
    buffer: &mut Buffer,
    place: Rect,
    picture: &Picture,
    moment: Moment,
    depth: Depth,
    lowSun: bool,
    stage: Option<&Stage>,
) {
    let fine = depth == Depth::Full;
    let rows = picture.len();
    for (row, line) in picture.iter().enumerate() {
        for (column, cell) in line.iter().enumerate() {
            if let Some(target) = buffer.cell_mut((place.x + column as u16, place.y + row as u16)) {
                let originalFore = Scene::twinkle(cell, column, row, rows, moment, fine);
                let (glyph, fore, ground) = match stage {
                    Some(stage) => {
                        stage.over(column, row, cell.glyph, originalFore, cell.ground, fine)
                    }
                    None => (cell.glyph, originalFore, cell.ground),
                };
                let (ink, paper) = match depth {
                    Depth::Full => {
                        let rgb = |[r, g, b]: Colour| Color::Rgb(r, g, b);
                        (rgb(fore), rgb(ground))
                    }
                    Depth::Indexed if lowSun => {
                        let untouched = (cell.glyph, originalFore, cell.ground);
                        lowLightTone(glyph, fore, ground, (glyph, fore, ground) != untouched)
                    }
                    Depth::Indexed => (
                        Color::Indexed(StageRendering::entry(fore)),
                        Color::Indexed(StageRendering::entry(ground)),
                    ),
                };
                target.set_char(glyph);
                target.set_style(Style::default().fg(ink).bg(paper));
            }
        }
    }
}
/// Draws the sky clock at the top of `area` and returns the rows it took: none
/// when the area is too small for it.
pub(super) fn draw(frame: &mut Frame, app: &mut App, area: Rect) -> u16 {
    let Some(place) = place(area) else {
        return 0;
    };
    let depth = app.depth;
    let fine = depth == Depth::Full;
    let moment = (app.clock)();
    let now = moment.floor() as i64;
    let second = if fine {
        now
    } else {
        now.div_euclid(COARSE_STEP) * COARSE_STEP
    };
    if app.sky.second != second {
        app.sky.pictures.clear();
        app.sky.second = second;
    }
    let size = (place.width as usize, (place.height - LINES_UNDER) as usize);
    if !app.sky.pictures.iter().any(|(kept, _)| *kept == size) {
        if app.sky.pictures.len() == KEPT_MOST {
            app.sky.pictures.remove(0);
        }
        let picture = Scene::picture(size.0, size.1, second as f64, &app.location, fine);
        app.sky.pictures.push((size, picture));
    }
    let (_, picture) = app
        .sky
        .pictures
        .iter()
        .find(|(kept, _)| *kept == size)
        .expect("The picture of this size was just kept");
    let stage = app.stageSeed.map(|seed| {
        let altitude = Scene::sunAltitude(moment, &app.location);
        let time = StageRendering::Time::at(moment, altitude, app.location.longitude);
        Stage::at(
            size.0,
            size.1,
            moment,
            seed,
            time,
            &app.stageWithout,
            app.stageLimits,
        )
    });
    paint(
        frame.buffer_mut(),
        place,
        picture,
        moment,
        depth,
        !fine && Scene::lowSun(Scene::sunAltitude(second as f64, &app.location)),
        stage.as_ref(),
    );
    place.height
}

#[cfg(test)]
#[path = "SkyClockTests.rs"]
mod Tests;
