//! Shows the sky clock where there is no conversation: at the top of the
//! lobby and at the top of the pane of a Session without messages.
use super::Controller::App;
use crate::{
    Canvas::{Colour, Dithered},
    Present::Depth,
    Sky::{
        Ephemeris::Moment,
        Scene::{self, Sky},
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

/// The smallest area that shows a picture, and the widest picture.
const ColumnsLeast: u16 = 40;
pub(super) const RowsLeast: u16 = 8;
const ColumnsMost: u16 = 200;
/// Columns of width for each row of sky at the most: a cell is twice as
/// high as it is wide, so the picture is at most as high as it is wide.
const ColumnsByRow: u16 = 2;
/// The line under the sky: the horizon.
const LinesUnder: u16 = 1;
/// Pictures kept at once: one for each pane size in sight.
const KeptMost: usize = 8;
/// Seconds between pictures where the light is not fine: the sky moves a
/// quarter of a degree in a minute, less than a dot.
const CoarseStep: i64 = 60;

/// The skies of the current second, by the size they were drawn for.
#[derive(Default)]
pub struct Kept {
    Second: i64,
    Pictures: Vec<((usize, usize), Sky)>,
}
/// The system clock in seconds since the Unix epoch; a clock set before the
/// epoch reads as negative.
pub fn SystemClock() -> Moment {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(Since) => Since.as_secs_f64(),
        Err(Before) => -Before.duration().as_secs_f64(),
    }
}
/// Set in the low-light palette only. Stage inks keep their palette entries,
/// whereas the air itself uses quieter shades to keep the warm edge narrow.
fn LowLightTone(Glyph: char, Fore: Colour, Ground: Colour, Staged: bool) -> (Color, Color) {
    let StageColour = |Colour| match StageRendering::AccentEntry(Colour) {
        Some(Explicit) => Explicit,
        // Non-accent colours use the scene palette.
        None => Scene::LowSkyEntry(Colour),
    };
    let Ink = if Staged {
        StageColour(Fore)
    } else if matches!(Glyph, ' ' | '▀' | '▄') {
        Scene::LowSkyEntry(Fore)
    } else {
        match StageRendering::Entry(Fore) {
            221 => 223,
            179 => 180,
            230 => 230,
            255 => 254,
            _ => Scene::LowSkyEntry(Fore),
        }
    };
    let Ground = if Staged {
        StageColour(Ground)
    } else {
        Scene::LowSkyEntry(Ground)
    };
    (
        Color::Indexed(if Glyph == '▁' { 249 } else { Ink }),
        Color::Indexed(Ground),
    )
}

/// Where the picture goes in an area: at its top, as wide as the area allows
/// and as high as it allows, up to a square. The sky shows where nothing is
/// said yet, at the start and while the terminal waits, and takes the room
/// it is given; a terminal that changes its size gets a picture of the new
/// size at the next frame. None when the area is too small.
fn Place(Area: Rect) -> Option<Rect> {
    if Area.width < ColumnsLeast || Area.height < RowsLeast {
        return None;
    }
    let Width = Area.width.min(ColumnsMost);
    let Sky = (Width / ColumnsByRow).min(Area.height - LinesUnder);
    let Height = Sky + LinesUnder;
    Some(Rect {
        x: Area.x + (Area.width - Width) / 2,
        y: Area.y,
        width: Width,
        height: Height,
    })
}
/// Paints the kept sky at this moment, with its stars twinkling and the
/// motion of the night, and the stage of this moment in front of it.
fn Paint(
    Buffer: &mut Buffer,
    Place: Rect,
    Sky: &Sky,
    Moment: Moment,
    Depth: Depth,
    LowSun: bool,
    Stage: Option<&Stage>,
) {
    let Fine = Depth == Depth::Full;
    let Picture = Sky.Cells(Moment);
    for (Row, Line) in Picture.iter().enumerate() {
        for (Column, Cell) in Line.iter().enumerate() {
            if let Some(Target) = Buffer.cell_mut((Place.x + Column as u16, Place.y + Row as u16)) {
                let (Glyph, Fore, Ground) = match Stage {
                    Some(Stage) => {
                        Stage.Over(Column, Row, Cell.Glyph, Cell.Fore, Cell.Ground, Fine)
                    }
                    None => (Cell.Glyph, Cell.Fore, Cell.Ground),
                };
                let Staged = (Glyph, Fore, Ground) != (Cell.Glyph, Cell.Fore, Cell.Ground);
                let (Ink, Paper) = match Depth {
                    Depth::Full => {
                        let Rgb = |[R, G, B]: Colour| Color::Rgb(R, G, B);
                        (Rgb(Fore), Rgb(Ground))
                    }
                    // The sky's pixels take their entries through the dither.
                    Depth::Indexed if !Staged => {
                        let Upper =
                            |Colour| Color::Indexed(Dithered(Colour, Column, Row * 2, LowSun));
                        let Lower =
                            |Colour| Color::Indexed(Dithered(Colour, Column, Row * 2 + 1, LowSun));
                        match Glyph {
                            '▁' => (Color::Indexed(249), Lower(Ground)),
                            ' ' => (Lower(Ground), Lower(Ground)),
                            _ => (Upper(Fore), Lower(Ground)),
                        }
                    }
                    Depth::Indexed if LowSun => LowLightTone(Glyph, Fore, Ground, true),
                    Depth::Indexed => (
                        Color::Indexed(StageRendering::Entry(Fore)),
                        Color::Indexed(StageRendering::Entry(Ground)),
                    ),
                };
                Target.set_char(Glyph);
                Target.set_style(Style::default().fg(Ink).bg(Paper));
            }
        }
    }
}
/// Draws the sky clock at the top of `area` and returns the rows it took: none
/// when the area is too small for it.
pub(super) fn Draw(Frame: &mut Frame, App: &mut App, Area: Rect) -> u16 {
    let Some(Place) = Place(Area) else {
        return 0;
    };
    let Depth = App.Depth;
    let Fine = Depth == Depth::Full;
    let Moment = (App.Clock)();
    let Now = Moment.floor() as i64;
    let Second = if Fine {
        Now
    } else {
        Now.div_euclid(CoarseStep) * CoarseStep
    };
    if App.Sky.Second != Second {
        App.Sky.Pictures.clear();
        App.Sky.Second = Second;
    }
    let Size = (Place.width as usize, (Place.height - LinesUnder) as usize);
    if !App.Sky.Pictures.iter().any(|(Kept, _)| *Kept == Size) {
        if App.Sky.Pictures.len() == KeptMost {
            App.Sky.Pictures.remove(0);
        }
        let Sky = Scene::Sky(Size.0, Size.1, Second as f64, &App.Location, Fine);
        App.Sky.Pictures.push((Size, Sky));
    }
    let (_, Sky) = App
        .Sky
        .Pictures
        .iter()
        .find(|(Kept, _)| *Kept == Size)
        .expect("The picture of this size was just kept");
    let Stage = App.StageSeed.map(|Seed| {
        let Altitude = Scene::SunAltitude(Moment, &App.Location);
        let Time = StageRendering::Time::At(Moment, Altitude, App.Location.Longitude);
        Stage::At(
            Size.0,
            Size.1,
            Moment,
            Seed,
            Time,
            &App.StageWithout,
            App.StageLimits,
        )
    });
    Paint(
        Frame.buffer_mut(),
        Place,
        Sky,
        Moment,
        Depth,
        !Fine && Scene::LowSun(Scene::SunAltitude(Second as f64, &App.Location)),
        Stage.as_ref(),
    );
    Place.height
}

#[cfg(test)]
#[path = "SkyClockTests.rs"]
mod Tests;
