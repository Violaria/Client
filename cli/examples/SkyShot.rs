//! Writes the sky clock of a moment as a picture, for looking at it outside a
//! terminal: each cell is 8 by 16 screen pixels, its halves in their colours.
//!
//!     SkyShot COLUMNS ROWS MOMENT LATITUDE LONGITUDE OUT.ppm [--indexed] [--seed N]
//!
//! MOMENT is seconds since the Unix epoch. `--indexed` shows the colours of
//! the 256-colour palette entries the terminal would take; `--seed` lays the
//! stage of that seed in front of the sky.
use ArmillaryCli::{
    Canvas::{Colour, Dithered, EntryColour},
    Sky::{
        Location, Scene,
        StageRendering::{Limits, Stage, Time},
    },
};
use std::io::Write;

fn main() {
    let Arguments: Vec<String> = std::env::args().collect();
    let Number = |Index: usize| -> f64 { Arguments[Index].parse().expect("A number") };
    let (Columns, Rows) = (Number(1) as usize, Number(2) as usize);
    let Moment = Number(3);
    let Location = Location {
        Latitude: Number(4),
        Longitude: Number(5),
    };
    let Out = &Arguments[6];
    let Indexed = Arguments.iter().any(|Argument| Argument == "--indexed");
    let Seed = Arguments
        .iter()
        .position(|Argument| Argument == "--seed")
        .map(|Index| Arguments[Index + 1].parse::<u64>().expect("A seed"));
    let Sky = Scene::Sky(Columns, Rows, Moment, &Location, !Indexed);
    let Neutral = Scene::LowSun(Scene::SunAltitude(Moment, &Location));
    let Picture = Sky.Cells(Moment);
    let Stage = Seed.map(|Seed| {
        let Altitude = Scene::SunAltitude(Moment, &Location);
        Stage::At(
            Columns,
            Rows,
            Moment,
            Seed,
            Time::At(Moment, Altitude, Location.Longitude),
            &[],
            Limits::default(),
        )
    });
    let (Width, Height) = (Columns * 8, Picture.len() * 16);
    let mut Pixels = vec![[0u8; 3]; Width * Height];
    for (Row, Line) in Picture.iter().enumerate() {
        for (Column, Cell) in Line.iter().enumerate() {
            let (Glyph, Fore, Ground) = match &Stage {
                Some(Stage) => {
                    Stage.Over(Column, Row, Cell.Glyph, Cell.Fore, Cell.Ground, !Indexed)
                }
                None => (Cell.Glyph, Cell.Fore, Cell.Ground),
            };
            let Shown = |Colour: Colour, Lower: bool| -> Colour {
                if Indexed {
                    EntryColour(Dithered(
                        Colour,
                        Column,
                        Row * 2 + usize::from(Lower),
                        Neutral,
                    ))
                } else {
                    Colour
                }
            };
            for Y in 0..16 {
                for X in 0..8 {
                    let Drawn = match Glyph {
                        '▀' => Y < 8,
                        '▄' => Y >= 8,
                        '█' => true,
                        '▁' => Y >= 14,
                        ' ' => false,
                        // A Braille dot: two by two screen pixels in its place of the two by four.
                        '\u{2801}'..='\u{28FF}' => {
                            let Bits = u32::from(Glyph) - 0x2800;
                            let Places = [
                                (0, 0),
                                (0, 1),
                                (0, 2),
                                (1, 0),
                                (1, 1),
                                (1, 2),
                                (0, 3),
                                (1, 3),
                            ];
                            Places.iter().enumerate().any(|(Bit, &(Across, Down))| {
                                Bits >> Bit & 1 == 1
                                    && (1 + Across * 4..3 + Across * 4).contains(&X)
                                    && (1 + Down * 4..3 + Down * 4).contains(&Y)
                            })
                        }
                        // Other characters of the stage: their foreground over the middle of the cell.
                        _ => (2..6).contains(&X) && (4..12).contains(&Y),
                    };
                    let Colour = if Drawn {
                        Shown(Fore, Y >= 8)
                    } else {
                        Shown(Ground, Y >= 8)
                    };
                    Pixels[(Row * 16 + Y) * Width + Column * 8 + X] = Colour;
                }
            }
        }
    }
    let mut File = std::fs::File::create(Out).expect("The picture file");
    write!(File, "P6\n{Width} {Height}\n255\n").expect("The heading");
    File.write_all(&Pixels.concat()).expect("The pixels");
}
