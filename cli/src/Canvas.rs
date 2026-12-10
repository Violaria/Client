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

const GAMMA: f32 = 2.2;
/// Braille dot bits by row and column of the dot in its cell.
const BRAILLE: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];
/// Quarter-block characters by the quarters they draw: bit 0 upper left,
/// bit 1 upper right, bit 2 lower left, bit 3 lower right.
pub const QUARTERS: [char; 16] = [
    ' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█',
];
/// Samples along each side of a quarter of a cell when a patch is drawn.
const PATCH_SAMPLES: usize = 5;
/// Two groups of a split closer than this, summed over the channels, are one colour.
const SAME_COLOUR: i32 = 10;

pub fn dotBit(column: usize, row: usize) -> u8 {
    BRAILLE[row][column]
}

pub fn braille(dots: u8) -> char {
    char::from_u32(0x2800 + u32::from(dots)).expect("A Braille pattern")
}

pub fn linear(colour: Colour) -> Light {
    colour.map(|value| (f32::from(value) / 255.0).powf(GAMMA))
}
pub fn shown(light: Light) -> Colour {
    light.map(|value| (255.0 * value.clamp(0.0, 1.0).powf(1.0 / GAMMA)).round() as u8)
}
/// `from` moved toward `to` by `share`, which is held within 0..=1.
pub fn mix(from: Colour, to: Colour, share: f32) -> Colour {
    let share = share.clamp(0.0, 1.0);
    [0, 1, 2].map(|index| {
        let (from, to) = (f32::from(from[index]), f32::from(to[index]));
        (from + (to - from) * share).round() as u8
    })
}
fn brightness(colour: Colour) -> u32 {
    colour.iter().map(|value| u32::from(*value)).sum()
}

/// One cell of the finished picture. `fore` colours the character; a space
/// shows the ground alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub glyph: char,
    pub fore: Colour,
    pub ground: Colour,
}
#[derive(Clone, Copy)]
struct Mark {
    glyph: char,
    fore: Colour,
    /// The ground a patch chose; a plain mark stands on the ground under it.
    ground: Option<Colour>,
}
pub struct Canvas {
    columns: usize,
    rows: usize,
    /// The ground in half-cell pixels, `columns` wide and `2 × rows` high.
    field: Vec<Colour>,
    dots: Vec<u8>,
    dotColours: Vec<Colour>,
    marks: Vec<Option<Mark>>,
}
impl Canvas {
    /// A canvas whose ground is `ground` at each half-cell pixel.
    pub fn new(columns: usize, rows: usize, ground: impl Fn(usize, usize) -> Colour) -> Self {
        let mut field = Vec::with_capacity(columns * rows * 2);
        for y in 0..rows * 2 {
            for x in 0..columns {
                field.push(ground(x, y));
            }
        }
        Self {
            columns,
            rows,
            field,
            dots: vec![0; columns * rows],
            dotColours: vec![[0; 3]; columns * rows],
            marks: vec![None; columns * rows],
        }
    }
    pub fn columns(&self) -> usize {
        self.columns
    }
    pub fn rows(&self) -> usize {
        self.rows
    }
    /// The ground at a half-cell pixel.
    pub fn pixel(&self, x: usize, y: usize) -> Colour {
        self.field[y * self.columns + x]
    }
    pub fn setPixel(&mut self, x: usize, y: usize, colour: Colour) {
        self.field[y * self.columns + x] = colour;
    }
    /// Sets one of the `2 × columns` by `4 × rows` dots. The dots of a cell
    /// share one colour: the brightest given.
    pub fn dot(&mut self, x: usize, y: usize, colour: Colour) {
        if x >= self.columns * 2 || y >= self.rows * 4 {
            return;
        }
        let cell = y / 4 * self.columns + x / 2;
        if self.dots[cell] == 0 || brightness(colour) > brightness(self.dotColours[cell]) {
            self.dotColours[cell] = colour;
        }
        self.dots[cell] |= dotBit(x % 2, y % 4);
    }
    /// Puts a character at a cell, in place of its dots.
    pub fn mark(&mut self, column: usize, row: usize, glyph: char, fore: Colour) {
        if column < self.columns && row < self.rows {
            self.marks[row * self.columns + column] = Some(Mark {
                glyph,
                fore,
                ground: None,
            });
        }
    }
    pub fn marked(&self, column: usize, row: usize) -> bool {
        self.marks[row * self.columns + column].is_some()
    }
    /// Removes the dots and the mark of a cell.
    pub fn clear(&mut self, column: usize, row: usize) {
        if column < self.columns && row < self.rows {
            self.dots[row * self.columns + column] = 0;
            self.marks[row * self.columns + column] = None;
        }
    }
    /// Draws a shape over the cells `columns` × `rows`. `colour` gives the
    /// colour at a point, from the point (in cell widths from the left, and
    /// half cell heights from the top) and the ground under it; a point it
    /// leaves as it was is outside the shape. A cell the shape does not touch
    /// stays as it is.
    pub fn patch(
        &mut self,
        columns: std::ops::Range<usize>,
        rows: std::ops::Range<usize>,
        colour: impl Fn(f32, f32, Colour) -> Colour,
    ) {
        for row in rows.start..rows.end.min(self.rows) {
            for column in columns.start..columns.end.min(self.columns) {
                let mut quarters = [[0.0f32; 3]; 4];
                let mut touched = false;
                for (index, quarter) in quarters.iter_mut().enumerate() {
                    let under = self.pixel(column, row * 2 + index / 2);
                    let left = column as f32 + (index % 2) as f32 * 0.5;
                    let top = (row * 2 + index / 2) as f32;
                    for sample in 0..PATCH_SAMPLES * PATCH_SAMPLES {
                        let x = left
                            + ((sample % PATCH_SAMPLES) as f32 + 0.5) / PATCH_SAMPLES as f32 * 0.5;
                        let y =
                            top + ((sample / PATCH_SAMPLES) as f32 + 0.5) / PATCH_SAMPLES as f32;
                        let drawn = colour(x, y, under);
                        touched |= drawn != under;
                        for (sum, value) in quarter.iter_mut().zip(drawn) {
                            *sum += f32::from(value);
                        }
                    }
                    *quarter = quarter.map(|sum| sum / (PATCH_SAMPLES * PATCH_SAMPLES) as f32);
                }
                if touched {
                    self.marks[row * self.columns + column] = Some(split(&quarters));
                    self.dots[row * self.columns + column] = 0;
                }
            }
        }
    }
    /// The finished picture, row by row.
    pub fn cells(&self) -> Vec<Vec<Cell>> {
        (0..self.rows)
            .map(|row| {
                (0..self.columns)
                    .map(|column| self.cell(column, row))
                    .collect()
            })
            .collect()
    }
    fn cell(&self, column: usize, row: usize) -> Cell {
        let (upper, lower) = (self.pixel(column, row * 2), self.pixel(column, row * 2 + 1));
        let index = row * self.columns + column;
        let between = mix(upper, lower, 0.5);
        if let Some(mark) = self.marks[index] {
            if let Some(ground) = mark.ground {
                return Cell {
                    glyph: mark.glyph,
                    fore: mark.fore,
                    ground,
                };
            }
            return Cell {
                glyph: mark.glyph,
                fore: mark.fore,
                ground: between,
            };
        }
        if self.dots[index] != 0 {
            return Cell {
                glyph: braille(self.dots[index]),
                fore: self.dotColours[index],
                ground: between,
            };
        }
        // A cell without a character shows both of its halves.
        Cell {
            glyph: if upper == lower { ' ' } else { '▀' },
            fore: upper,
            ground: lower,
        }
    }
}
/// The character and two colours that lose least of four quarter colours.
/// Where rows of text do not quite touch, the gap shows the ground colour, so
/// the ground takes the group that holds the lower half.
fn split(quarters: &[[f32; 3]; 4]) -> Mark {
    let mean = |mask: u8, drawn: bool| -> Option<[f32; 3]> {
        let group: Vec<_> = (0..4)
            .filter(|index| (mask >> index & 1 == 1) == drawn)
            .map(|index| quarters[index])
            .collect();
        (!group.is_empty()).then(|| {
            [0, 1, 2].map(|channel| {
                group.iter().map(|colour| colour[channel]).sum::<f32>() / group.len() as f32
            })
        })
    };
    let error = |mask: u8| -> f32 {
        (0..4)
            .map(|index| {
                let centre = mean(mask, mask >> index & 1 == 1).expect("The quarter's own group");
                (0..3)
                    .map(|channel| (quarters[index][channel] - centre[channel]).powi(2))
                    .sum::<f32>()
            })
            .sum()
    };
    // A mask and its complement are the same split; masks 0..8 hold each once.
    let mut best = 0u8;
    for mask in 1..8u8 {
        if error(mask) < error(best) - 1e-3 {
            best = mask;
        }
    }
    let colour = |light: [f32; 3]| light.map(|value| value.round() as u8);
    let whole = colour(mean(0, false).expect("All four quarters"));
    let Some(drawn) = mean(best, true) else {
        return Mark {
            glyph: ' ',
            fore: whole,
            ground: Some(whole),
        };
    };
    let (mut mask, mut fore) = (best, colour(drawn));
    let mut ground =
        colour(mean(best, false).expect("Masks under 8 leave the lower right quarter"));
    let apart: i32 = (0..3)
        .map(|channel| (i32::from(fore[channel]) - i32::from(ground[channel])).abs())
        .sum();
    if apart < SAME_COLOUR {
        return Mark {
            glyph: ' ',
            fore: whole,
            ground: Some(whole),
        };
    }
    if mask & 0b1100 == 0b1100 {
        mask = !mask & 0b1111;
        std::mem::swap(&mut fore, &mut ground);
    }
    Mark {
        glyph: QUARTERS[usize::from(mask)],
        fore,
        ground: Some(ground),
    }
}

/// The lightness under which a blue takes each palette entry.
const BLUE_ENTRIES: [(u16, u8); 3] = [(34, 17), (104, 18), (150, 61)];
const LIGHTEST_BLUE: u8 = 146;
const WHITE_ENTRY: u8 = 255;
/// The twilight: a colour is redder than gold by this much of red over
/// green, and takes the amber or one of two roses.
const WARM_OVER_GOLD: u16 = 60;
const AMBER_ENTRY: u8 = 173;
const ROSE_ENTRY: u8 = 174;
const PALE_ROSE_ENTRY: u8 = 181;
const BLACK_ENTRY: u8 = 16;
/// The entry of the 256-colour palette that plays a colour's part.
///
/// The palette has few colours of the families the client's pictures use:
/// deep blue, gold and silver white, and the amber and rose of the twilight.
/// A colour takes the entry of its family by its lightness. The nearest entry
/// would not do: for a dark blue it is a grey.
pub fn entry(colour: Colour) -> u8 {
    let [red, green, blue] = colour.map(u16::from);
    let (least, most) = (red.min(green).min(blue), red.max(green).max(blue));
    if least > 200 && most - least < 40 {
        return WHITE_ENTRY;
    }
    let (mut red, mut green) = (red, green);
    if red > blue + 20 {
        let light = (red + green) / 2;
        if light > 120 && red > green + WARM_OVER_GOLD {
            // Redder than gold: rose where the blue is no less than the green, else amber.
            return match (blue + 10 >= green, green > 170) {
                (true, true) => PALE_ROSE_ENTRY,
                (true, false) => ROSE_ENTRY,
                (false, _) => AMBER_ENTRY,
            };
        }
        if light > 120 {
            return match (blue > 170, light > 200) {
                (true, _) => 230,
                (false, true) => 221,
                (false, false) => 179,
            };
        }
        // Too dim to be gold: the blue under it.
        (red, green) = (red.min(blue), green.min(blue));
    }
    let light = (red + green) / 2;
    if light < 10 && blue < 40 {
        return BLACK_ENTRY;
    }
    BLUE_ENTRIES
        .iter()
        .find(|(limit, _)| light < *limit)
        .map_or(LIGHTEST_BLUE, |(_, entry)| *entry)
}

#[cfg(test)]
mod Tests {
    use super::*;
    const NIGHT: Colour = [20, 28, 84];
    const GOLD: Colour = [238, 198, 96];
    #[test]
    fn lightAddsInLinearValuesAndIsShownThroughTheGamma() {
        // Two equal lights are twice the light, which is less than twice the shown value.
        let one = linear([100, 100, 100]);
        let both = shown(one.map(|value| value * 2.0));
        assert_eq!(both, [137, 137, 137]);
        assert_eq!(shown(linear([0, 128, 255])), [0, 128, 255]);
        assert_eq!(shown([2.0, -1.0, 0.0]), [255, 0, 0]);
    }
    #[test]
    fn aCellWithoutACharacterShowsBothHalvesAndACharacterStandsOnTheirMean() {
        let mut canvas = Canvas::new(
            3,
            1,
            |_, y| if y == 0 { [10, 10, 40] } else { [30, 30, 80] },
        );
        canvas.dot(2, 0, [100, 80, 40]);
        canvas.dot(3, 3, GOLD);
        canvas.mark(2, 0, '✦', GOLD);
        let cells = canvas.cells();
        assert_eq!(
            cells[0][0],
            Cell {
                glyph: '▀',
                fore: [10, 10, 40],
                ground: [30, 30, 80]
            }
        );
        // The upper left dot (0x01) and the lower right one (0x80), in the brightest colour given.
        assert_eq!(
            cells[0][1],
            Cell {
                glyph: '\u{2881}',
                fore: GOLD,
                ground: [20, 20, 60]
            }
        );
        assert_eq!(cells[0][2].glyph, '✦');
        assert_eq!(cells[0][2].ground, [20, 20, 60]);
        // A dot outside the canvas is not drawn.
        canvas.dot(6, 0, GOLD);
        canvas.dot(0, 4, GOLD);
        assert_eq!(canvas.cells()[0][0].glyph, '▀');
    }
    #[test]
    fn aPatchKeepsAVerticalEdgeToHalfACellAndAHorizontalEdgeInTheGround() {
        let mut canvas = Canvas::new(2, 2, |_, _| NIGHT);
        // Gold right of x = 0.5 in the first row: the right half of the first cell and all of the second.
        canvas.patch(0..2, 0..1, |x, _, under| if x > 0.5 { GOLD } else { under });
        // Gold in the lower half of the second row.
        canvas.patch(0..2, 1..2, |_, y, under| if y > 3.0 { GOLD } else { under });
        let cells = canvas.cells();
        assert_eq!(
            cells[0][0],
            Cell {
                glyph: '▌',
                fore: NIGHT,
                ground: GOLD
            }
        );
        assert_eq!((cells[0][1].glyph, cells[0][1].ground), (' ', GOLD));
        // The lower half is gold, so gold is the ground and the character draws the night above it.
        assert_eq!(
            cells[1][0],
            Cell {
                glyph: '▀',
                fore: NIGHT,
                ground: GOLD
            }
        );
    }
    #[test]
    fn aPatchSoftensAnEdgeThatCrossesAQuarterAndLeavesUntouchedCellsAlone() {
        let mut canvas = Canvas::new(3, 1, |_, _| NIGHT);
        canvas.dot(4, 0, GOLD);
        // The edge at x = 0.3 crosses the left quarters of the first cell; two samples in five lie right of it.
        canvas.patch(0..2, 0..1, |x, _, under| if x > 0.3 { GOLD } else { under });
        let cells = canvas.cells();
        assert_eq!(cells[0][0].glyph, '▌');
        // The left group is two fifths gold; the right group is gold.
        assert_eq!(cells[0][0].ground, GOLD);
        assert_eq!(cells[0][0].fore, mix(NIGHT, GOLD, 0.4));
        // The third cell was outside the patch and keeps its dot.
        assert_eq!(cells[0][2].glyph, '\u{2801}');
    }
    #[test]
    fn everyColourTakesAPaletteEntryOfItsOwnFamily() {
        let blues = [17, 18, 61, 146];
        for (colour, entries) in [
            ([11, 14, 50], &blues[..1]),
            ([22, 30, 90], &blues[..1]),
            ([60, 72, 150], &blues[1..2]),
            ([110, 126, 200], &blues[2..3]),
            ([146, 154, 192], &blues[3..]),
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
            ([70, 60, 40], &blues[1..2]),
        ] {
            assert!(
                entries.contains(&entry(colour)),
                "{colour:?} is entry {}",
                entry(colour)
            );
        }
    }
}
