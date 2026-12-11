//! A picture for the terminal, built from layers and shown as cells.
//!
//! A cell holds one character and two colours, which is little. The layers
//! use what a cell does have:
//! - the ground: a colour for each half of a cell, computed as light and so
//!   as fine in value as the terminal's colours;
//! - dots: eight to a cell, drawn as Braille characters;
//! - marks: a character at a cell;
//! - patches: a shape given as a function of the point, kept in each cell as
//!   the two-colour quarter-block character that loses least of it.
//!
//! The canvas knows nothing of what is drawn. Colours leave it as 24-bit
//! values; `entry` gives the 256-colour palette entry that plays a colour's
//! part.

/// A colour as the terminal takes it.
pub type Colour = [u8; 3];
/// A colour as light: linear values, which add as lights add.
pub type Light = [f32; 3];

const Gamma: f32 = 2.2;
/// Braille dot bits by row and column of the dot in its cell.
const BrailleBits: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];
/// Quarter-block characters by the quarters they draw: bit 0 upper left,
/// bit 1 upper right, bit 2 lower left, bit 3 lower right.
pub const QuarterMarks: [char; 16] = [
    ' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█',
];
/// Samples along each side of a quarter of a cell when a patch is drawn.
const PatchSamples: usize = 5;
/// Two groups of a split closer than this, summed over the channels, are one colour.
const SameColour: i32 = 10;

pub fn DotBit(Column: usize, Row: usize) -> u8 {
    BrailleBits[Row][Column]
}

pub fn Braille(Dots: u8) -> char {
    char::from_u32(0x2800 + u32::from(Dots)).expect("A Braille pattern")
}

pub fn Linear(Colour: Colour) -> Light {
    Colour.map(|Value| (f32::from(Value) / 255.0).powf(Gamma))
}
pub fn Shown(Light: Light) -> Colour {
    Light.map(|Value| (255.0 * Value.clamp(0.0, 1.0).powf(1.0 / Gamma)).round() as u8)
}
/// `from` moved toward `to` by `share`, which is held within 0..=1.
pub fn Mix(From: Colour, To: Colour, Share: f32) -> Colour {
    let Share = Share.clamp(0.0, 1.0);
    [0, 1, 2].map(|Index| {
        let (From, To) = (f32::from(From[Index]), f32::from(To[Index]));
        (From + (To - From) * Share).round() as u8
    })
}
fn Brightness(Colour: Colour) -> u32 {
    Colour.iter().map(|Value| u32::from(*Value)).sum()
}

/// One cell of the finished picture. `fore` colours the character; a space
/// shows the ground alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub Glyph: char,
    pub Fore: Colour,
    pub Ground: Colour,
}
#[derive(Clone, Copy)]
struct Mark {
    Glyph: char,
    Fore: Colour,
    /// The ground a patch chose; a plain mark stands on the ground under it.
    Ground: Option<Colour>,
}
pub struct Canvas {
    Columns: usize,
    Rows: usize,
    /// The ground in half-cell pixels, `columns` wide and `2 × rows` high.
    Field: Vec<Colour>,
    Dots: Vec<u8>,
    DotColours: Vec<Colour>,
    Marks: Vec<Option<Mark>>,
}
impl Canvas {
    /// A canvas whose ground is `ground` at each half-cell pixel.
    pub fn New(Columns: usize, Rows: usize, Ground: impl Fn(usize, usize) -> Colour) -> Self {
        let mut Field = Vec::with_capacity(Columns * Rows * 2);
        for Y in 0..Rows * 2 {
            for X in 0..Columns {
                Field.push(Ground(X, Y));
            }
        }
        Self {
            Columns,
            Rows,
            Field,
            Dots: vec![0; Columns * Rows],
            DotColours: vec![[0; 3]; Columns * Rows],
            Marks: vec![None; Columns * Rows],
        }
    }
    pub fn Columns(&self) -> usize {
        self.Columns
    }
    pub fn Rows(&self) -> usize {
        self.Rows
    }
    /// The ground at a half-cell pixel.
    pub fn Pixel(&self, X: usize, Y: usize) -> Colour {
        self.Field[Y * self.Columns + X]
    }
    pub fn SetPixel(&mut self, X: usize, Y: usize, Colour: Colour) {
        self.Field[Y * self.Columns + X] = Colour;
    }
    /// Sets one of the `2 × columns` by `4 × rows` dots. The dots of a cell
    /// share one colour: the brightest given.
    pub fn Dot(&mut self, X: usize, Y: usize, Colour: Colour) {
        if X >= self.Columns * 2 || Y >= self.Rows * 4 {
            return;
        }
        let Cell = Y / 4 * self.Columns + X / 2;
        if self.Dots[Cell] == 0 || Brightness(Colour) > Brightness(self.DotColours[Cell]) {
            self.DotColours[Cell] = Colour;
        }
        self.Dots[Cell] |= DotBit(X % 2, Y % 4);
    }
    /// Puts a character at a cell, in place of its dots.
    pub fn Mark(&mut self, Column: usize, Row: usize, Glyph: char, Fore: Colour) {
        if Column < self.Columns && Row < self.Rows {
            self.Marks[Row * self.Columns + Column] = Some(Mark {
                Glyph,
                Fore,
                Ground: None,
            });
        }
    }
    pub fn Marked(&self, Column: usize, Row: usize) -> bool {
        self.Marks[Row * self.Columns + Column].is_some()
    }
    /// Removes the dots and the mark of a cell.
    pub fn Clear(&mut self, Column: usize, Row: usize) {
        if Column < self.Columns && Row < self.Rows {
            self.Dots[Row * self.Columns + Column] = 0;
            self.Marks[Row * self.Columns + Column] = None;
        }
    }
    /// Draws a shape over the cells `columns` × `rows`. `colour` gives the
    /// colour at a point, from the point (in cell widths from the left, and
    /// half cell heights from the top) and the ground under it; a point it
    /// leaves as it was is outside the shape. A cell the shape does not touch
    /// stays as it is.
    pub fn Patch(
        &mut self,
        Columns: std::ops::Range<usize>,
        Rows: std::ops::Range<usize>,
        Colour: impl Fn(f32, f32, Colour) -> Colour,
    ) {
        for Row in Rows.start..Rows.end.min(self.Rows) {
            for Column in Columns.start..Columns.end.min(self.Columns) {
                let mut Quarters = [[0.0f32; 3]; 4];
                let mut Touched = false;
                for (Index, Quarter) in Quarters.iter_mut().enumerate() {
                    let Under = self.Pixel(Column, Row * 2 + Index / 2);
                    let Left = Column as f32 + (Index % 2) as f32 * 0.5;
                    let Top = (Row * 2 + Index / 2) as f32;
                    for Sample in 0..PatchSamples * PatchSamples {
                        let X = Left
                            + ((Sample % PatchSamples) as f32 + 0.5) / PatchSamples as f32 * 0.5;
                        let Y = Top + ((Sample / PatchSamples) as f32 + 0.5) / PatchSamples as f32;
                        let Drawn = Colour(X, Y, Under);
                        Touched |= Drawn != Under;
                        for (Sum, Value) in Quarter.iter_mut().zip(Drawn) {
                            *Sum += f32::from(Value);
                        }
                    }
                    *Quarter = Quarter.map(|Sum| Sum / (PatchSamples * PatchSamples) as f32);
                }
                if Touched {
                    self.Marks[Row * self.Columns + Column] = Some(Split(&Quarters));
                    self.Dots[Row * self.Columns + Column] = 0;
                }
            }
        }
    }
    /// The finished picture, row by row.
    pub fn Cells(&self) -> Vec<Vec<Cell>> {
        (0..self.Rows)
            .map(|Row| {
                (0..self.Columns)
                    .map(|Column| self.Cell(Column, Row))
                    .collect()
            })
            .collect()
    }
    fn Cell(&self, Column: usize, Row: usize) -> Cell {
        let (Upper, Lower) = (self.Pixel(Column, Row * 2), self.Pixel(Column, Row * 2 + 1));
        let Index = Row * self.Columns + Column;
        let Between = Mix(Upper, Lower, 0.5);
        if let Some(Mark) = self.Marks[Index] {
            if let Some(Ground) = Mark.Ground {
                return Cell {
                    Glyph: Mark.Glyph,
                    Fore: Mark.Fore,
                    Ground,
                };
            }
            return Cell {
                Glyph: Mark.Glyph,
                Fore: Mark.Fore,
                Ground: Between,
            };
        }
        if self.Dots[Index] != 0 {
            return Cell {
                Glyph: Braille(self.Dots[Index]),
                Fore: self.DotColours[Index],
                Ground: Between,
            };
        }
        // A cell without a character shows both of its halves.
        Cell {
            Glyph: if Upper == Lower { ' ' } else { '▀' },
            Fore: Upper,
            Ground: Lower,
        }
    }
}
/// The character and two colours that lose least of four quarter colours.
/// Where rows of text do not quite touch, the gap shows the ground colour, so
/// the ground takes the group that holds the lower half.
fn Split(Quarters: &[[f32; 3]; 4]) -> Mark {
    let Mean = |Mask: u8, Drawn: bool| -> Option<[f32; 3]> {
        let Group: Vec<_> = (0..4)
            .filter(|Index| (Mask >> Index & 1 == 1) == Drawn)
            .map(|Index| Quarters[Index])
            .collect();
        (!Group.is_empty()).then(|| {
            [0, 1, 2].map(|Channel| {
                Group.iter().map(|Colour| Colour[Channel]).sum::<f32>() / Group.len() as f32
            })
        })
    };
    let Error = |Mask: u8| -> f32 {
        (0..4)
            .map(|Index| {
                let Centre = Mean(Mask, Mask >> Index & 1 == 1).expect("The quarter's own group");
                (0..3)
                    .map(|Channel| (Quarters[Index][Channel] - Centre[Channel]).powi(2))
                    .sum::<f32>()
            })
            .sum()
    };
    // A mask and its complement are the same split; masks 0..8 hold each once.
    let mut Best = 0u8;
    for Mask in 1..8u8 {
        if Error(Mask) < Error(Best) - 1e-3 {
            Best = Mask;
        }
    }
    let Colour = |Light: [f32; 3]| Light.map(|Value| Value.round() as u8);
    let Whole = Colour(Mean(0, false).expect("All four quarters"));
    let Some(Drawn) = Mean(Best, true) else {
        return Mark {
            Glyph: ' ',
            Fore: Whole,
            Ground: Some(Whole),
        };
    };
    let (mut Mask, mut Fore) = (Best, Colour(Drawn));
    let mut Ground =
        Colour(Mean(Best, false).expect("Masks under 8 leave the lower right quarter"));
    let Apart: i32 = (0..3)
        .map(|Channel| (i32::from(Fore[Channel]) - i32::from(Ground[Channel])).abs())
        .sum();
    if Apart < SameColour {
        return Mark {
            Glyph: ' ',
            Fore: Whole,
            Ground: Some(Whole),
        };
    }
    if Mask & 0b1100 == 0b1100 {
        Mask = !Mask & 0b1111;
        std::mem::swap(&mut Fore, &mut Ground);
    }
    Mark {
        Glyph: QuarterMarks[usize::from(Mask)],
        Fore,
        Ground: Some(Ground),
    }
}

/// The lightness under which a blue takes each palette entry.
const BlueEntries: [(u16, u8); 3] = [(34, 17), (104, 18), (150, 61)];
const LightestBlue: u8 = 146;
const WhiteEntry: u8 = 255;
/// The twilight: a colour is redder than gold by this much of red over
/// green, and takes the amber or one of two roses.
const WarmOverGold: u16 = 60;
const AmberEntry: u8 = 173;
const RoseEntry: u8 = 174;
const PaleRoseEntry: u8 = 181;
const BlackEntry: u8 = 16;
/// The entry of the 256-colour palette that plays a colour's part.
///
/// The palette has few colours of the families the client's pictures use:
/// deep blue, gold and silver white, and the amber and rose of the twilight.
/// A colour takes the entry of its family by its lightness. The nearest entry
/// would not do: for a dark blue it is a grey.
pub fn Entry(Colour: Colour) -> u8 {
    let [Red, Green, Blue] = Colour.map(u16::from);
    let (Least, Most) = (Red.min(Green).min(Blue), Red.max(Green).max(Blue));
    if Least > 200 && Most - Least < 40 {
        return WhiteEntry;
    }
    let (mut Red, mut Green) = (Red, Green);
    if Red > Blue + 20 {
        let Light = (Red + Green) / 2;
        if Light > 120 && Red > Green + WarmOverGold {
            // Redder than gold: rose where the blue is no less than the green, else amber.
            return match (Blue + 10 >= Green, Green > 170) {
                (true, true) => PaleRoseEntry,
                (true, false) => RoseEntry,
                (false, _) => AmberEntry,
            };
        }
        if Light > 120 {
            return match (Blue > 170, Light > 200) {
                (true, _) => 230,
                (false, true) => 221,
                (false, false) => 179,
            };
        }
        // Too dim to be gold: the blue under it.
        (Red, Green) = (Red.min(Blue), Green.min(Blue));
    }
    let Light = (Red + Green) / 2;
    if Light < 10 && Blue < 40 {
        return BlackEntry;
    }
    BlueEntries
        .iter()
        .find(|(Limit, _)| Light < *Limit)
        .map_or(LightestBlue, |(_, Entry)| *Entry)
}

#[cfg(test)]
mod Tests {
    use super::*;
    const Night: Colour = [20, 28, 84];
    const Gold: Colour = [238, 198, 96];
    #[test]
    fn LightAddsInLinearValuesAndIsShownThroughTheGamma() {
        // Two equal lights are twice the light, which is less than twice the shown value.
        let One = Linear([100, 100, 100]);
        let Both = Shown(One.map(|Value| Value * 2.0));
        assert_eq!(Both, [137, 137, 137]);
        assert_eq!(Shown(Linear([0, 128, 255])), [0, 128, 255]);
        assert_eq!(Shown([2.0, -1.0, 0.0]), [255, 0, 0]);
    }
    #[test]
    fn ACellWithoutACharacterShowsBothHalvesAndACharacterStandsOnTheirMean() {
        let mut Canvas = Canvas::New(
            3,
            1,
            |_, Y| if Y == 0 { [10, 10, 40] } else { [30, 30, 80] },
        );
        Canvas.Dot(2, 0, [100, 80, 40]);
        Canvas.Dot(3, 3, Gold);
        Canvas.Mark(2, 0, '✦', Gold);
        let Cells = Canvas.Cells();
        assert_eq!(
            Cells[0][0],
            Cell {
                Glyph: '▀',
                Fore: [10, 10, 40],
                Ground: [30, 30, 80]
            }
        );
        // The upper left dot (0x01) and the lower right one (0x80), in the brightest colour given.
        assert_eq!(
            Cells[0][1],
            Cell {
                Glyph: '\u{2881}',
                Fore: Gold,
                Ground: [20, 20, 60]
            }
        );
        assert_eq!(Cells[0][2].Glyph, '✦');
        assert_eq!(Cells[0][2].Ground, [20, 20, 60]);
        // A dot outside the canvas is not drawn.
        Canvas.Dot(6, 0, Gold);
        Canvas.Dot(0, 4, Gold);
        assert_eq!(Canvas.Cells()[0][0].Glyph, '▀');
    }
    #[test]
    fn APatchKeepsAVerticalEdgeToHalfACellAndAHorizontalEdgeInTheGround() {
        let mut Canvas = Canvas::New(2, 2, |_, _| Night);
        // Gold right of x = 0.5 in the first row: the right half of the first cell and all of the second.
        Canvas.Patch(0..2, 0..1, |X, _, Under| if X > 0.5 { Gold } else { Under });
        // Gold in the lower half of the second row.
        Canvas.Patch(0..2, 1..2, |_, Y, Under| if Y > 3.0 { Gold } else { Under });
        let Cells = Canvas.Cells();
        assert_eq!(
            Cells[0][0],
            Cell {
                Glyph: '▌',
                Fore: Night,
                Ground: Gold
            }
        );
        assert_eq!((Cells[0][1].Glyph, Cells[0][1].Ground), (' ', Gold));
        // The lower half is gold, so gold is the ground and the character draws the night above it.
        assert_eq!(
            Cells[1][0],
            Cell {
                Glyph: '▀',
                Fore: Night,
                Ground: Gold
            }
        );
    }
    #[test]
    fn APatchSoftensAnEdgeThatCrossesAQuarterAndLeavesUntouchedCellsAlone() {
        let mut Canvas = Canvas::New(3, 1, |_, _| Night);
        Canvas.Dot(4, 0, Gold);
        // The edge at x = 0.3 crosses the left quarters of the first cell; two samples in five lie right of it.
        Canvas.Patch(0..2, 0..1, |X, _, Under| if X > 0.3 { Gold } else { Under });
        let Cells = Canvas.Cells();
        assert_eq!(Cells[0][0].Glyph, '▌');
        // The left group is two fifths gold; the right group is gold.
        assert_eq!(Cells[0][0].Ground, Gold);
        assert_eq!(Cells[0][0].Fore, Mix(Night, Gold, 0.4));
        // The third cell was outside the patch and keeps its dot.
        assert_eq!(Cells[0][2].Glyph, '\u{2801}');
    }
    #[test]
    fn EveryColourTakesAPaletteEntryOfItsOwnFamily() {
        let Blues = [17, 18, 61, 146];
        for (Colour, Entries) in [
            ([11, 14, 50], &Blues[..1]),
            ([22, 30, 90], &Blues[..1]),
            ([60, 72, 150], &Blues[1..2]),
            ([110, 126, 200], &Blues[2..3]),
            ([146, 154, 192], &Blues[3..]),
            ([238, 198, 96], &[221][..]),
            ([202, 164, 80], &[179][..]),
            ([255, 240, 204], &[230][..]),
            ([232, 232, 238], &[255][..]),
            ([8, 10, 30], &[16][..]),
            // The twilight: amber, rose, and the peach between amber and gold.
            ([244, 150, 72], &[173][..]),
            ([240, 128, 140], &[174][..]),
            ([246, 184, 180], &[181][..]),
            ([248, 196, 132], &[221][..]),
            // A gold too dim to be gold is the blue under it, not a brown.
            ([70, 60, 40], &Blues[1..2]),
        ] {
            assert!(
                Entries.contains(&Entry(Colour)),
                "{Colour:?} is entry {}",
                Entry(Colour)
            );
        }
    }
}
