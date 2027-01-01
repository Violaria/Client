//! A picture for the terminal: a canvas of light shown two pixels to a cell.
//!
//! The canvas is `columns` pixels wide and `2 × rows` high, each pixel a
//! square of half a cell. Layers add to it as lights add, or cover it by a
//! share; lights also go to a glow layer, which is blurred over the pixels around
//! and added before the picture is shown. A cell shows its upper pixel as
//! the colour of the upper half block and its lower pixel as the ground.
//!
//! The canvas knows nothing of what is drawn. Colours leave it as 24-bit
//! values; `dithered` gives the 256-colour palette entry of a pixel, and
//! `entry` the entry of a colour that stands alone.

/// A colour as the terminal takes it.
pub type Colour = [u8; 3];
/// A colour as light: linear values, which add as lights add.
pub type Light = [f32; 3];

const Gamma: f32 = 2.2;
/// The blurs of the glow layer, as box radii in pixels, and the share of
/// each added to the picture: one tight ring around the source.
const GlowBlurs: [(usize, f32); 1] = [(1, 0.35)];
/// Braille dot bits by row and column of the dot in its cell.
const BrailleBits: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];
/// Quarter-block characters by the quarters they draw: bit 0 upper left,
/// bit 1 upper right, bit 2 lower left, bit 3 lower right.
pub const QuarterMarks: [char; 16] = [
    ' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█',
];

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
/// `from` moved toward `to` by `share`, in light.
pub fn Blend(From: Light, To: Light, Share: f32) -> Light {
    let Share = Share.clamp(0.0, 1.0);
    [0, 1, 2].map(|Index| From[Index] + (To[Index] - From[Index]) * Share)
}
pub fn Scaled(Light: Light, Share: f32) -> Light {
    Light.map(|Value| Value * Share)
}

/// One cell of the finished picture. `fore` colours the character; a space
/// shows the ground alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub Glyph: char,
    pub Fore: Colour,
    pub Ground: Colour,
}
impl Cell {
    /// The cell that shows two pixels: the upper half block, or a space when they are one colour.
    pub fn Halves(Upper: Colour, Lower: Colour) -> Self {
        Self {
            Glyph: if Upper == Lower { ' ' } else { '▀' },
            Fore: Upper,
            Ground: Lower,
        }
    }
    /// The colours of the upper and the lower pixel, where the cell shows two pixels.
    pub fn Pixels(&self) -> Option<(Colour, Colour)> {
        match self.Glyph {
            ' ' => Some((self.Ground, self.Ground)),
            '▀' => Some((self.Fore, self.Ground)),
            '▄' => Some((self.Ground, self.Fore)),
            '█' => Some((self.Fore, self.Fore)),
            _ => None,
        }
    }
}
#[derive(Clone)]
pub struct Canvas {
    Columns: usize,
    Rows: usize,
    Field: Vec<Light>,
    Glow: Vec<Light>,
}
impl Canvas {
    /// A canvas whose light is `ground` at each pixel.
    pub fn New(Columns: usize, Rows: usize, Ground: impl Fn(usize, usize) -> Light) -> Self {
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
            Glow: vec![[0.0; 3]; Columns * Rows * 2],
        }
    }
    pub fn Columns(&self) -> usize {
        self.Columns
    }
    pub fn Rows(&self) -> usize {
        self.Rows
    }
    /// The pixels across and down.
    pub fn Width(&self) -> usize {
        self.Columns
    }
    pub fn Height(&self) -> usize {
        self.Rows * 2
    }
    fn Index(&self, X: i64, Y: i64) -> Option<usize> {
        let (Width, Height) = (self.Width() as i64, self.Height() as i64);
        ((0..Width).contains(&X) && (0..Height).contains(&Y)).then(|| (Y * Width + X) as usize)
    }
    /// The light at a pixel; none outside the canvas.
    pub fn At(&self, X: i64, Y: i64) -> Option<Light> {
        self.Index(X, Y).map(|Index| self.Field[Index])
    }
    /// Adds light at a pixel.
    pub fn Add(&mut self, X: i64, Y: i64, Light: Light) {
        if let Some(Index) = self.Index(X, Y) {
            let Pixel = &mut self.Field[Index];
            for Channel in 0..3 {
                Pixel[Channel] += Light[Channel];
            }
        }
    }
    /// Covers a pixel with light by a share, 1 for the whole pixel.
    pub fn Cover(&mut self, X: i64, Y: i64, Light: Light, Share: f32) {
        if let Some(Index) = self.Index(X, Y) {
            self.Field[Index] = Blend(self.Field[Index], Light, Share);
        }
    }
    /// Sets a pixel's light.
    pub fn Set(&mut self, X: i64, Y: i64, Light: Light) {
        self.Cover(X, Y, Light, 1.0);
    }
    /// Adds light that glows: to the pixel, and to the glow that spreads around it.
    pub fn Shine(&mut self, X: i64, Y: i64, Light: Light) {
        self.Add(X, Y, Light);
        self.Glow(X, Y, Light);
    }
    /// Adds to the glow alone: light that spreads around a pixel already drawn.
    pub fn Glow(&mut self, X: i64, Y: i64, Light: Light) {
        if let Some(Index) = self.Index(X, Y) {
            let Pixel = &mut self.Glow[Index];
            for Channel in 0..3 {
                Pixel[Channel] += Light[Channel];
            }
        }
    }
    /// The colours of the pixels, with the glow added.
    pub fn Colours(&self) -> Vec<Colour> {
        let mut Total = self.Field.clone();
        if self
            .Glow
            .iter()
            .any(|Light| Light.iter().any(|Value| *Value > 0.0))
        {
            for (Radius, Share) in GlowBlurs {
                let Spread = Blurred(&self.Glow, self.Width(), self.Height(), Radius);
                for (Pixel, Glow) in Total.iter_mut().zip(Spread) {
                    for Channel in 0..3 {
                        Pixel[Channel] += Glow[Channel] * Share;
                    }
                }
            }
        }
        Total.into_iter().map(Shown).collect()
    }
    /// The finished picture, row by row.
    pub fn Cells(&self) -> Vec<Vec<Cell>> {
        let Colours = self.Colours();
        let Width = self.Width();
        (0..self.Rows)
            .map(|Row| {
                (0..self.Columns)
                    .map(|Column| {
                        Cell::Halves(
                            Colours[Row * 2 * Width + Column],
                            Colours[(Row * 2 + 1) * Width + Column],
                        )
                    })
                    .collect()
            })
            .collect()
    }
}
/// A box blur of `radius`, three times over, which is near a Gaussian.
fn Blurred(Field: &[Light], Width: usize, Height: usize, Radius: usize) -> Vec<Light> {
    let mut Field = Field.to_vec();
    let mut Line = Vec::new();
    for _ in 0..3 {
        for (Length, Step, Starts) in [
            (Width, 1, (0..Height).map(|Y| Y * Width).collect::<Vec<_>>()),
            (Height, Width, (0..Width).collect()),
        ] {
            for Start in Starts {
                Line.clear();
                Line.extend((0..Length).map(|Index| Field[Start + Index * Step]));
                let mut Sum = [0.0f32; 3];
                let Span = (2 * Radius + 1) as f32;
                for Pixel in Line.iter().take(Radius) {
                    for Channel in 0..3 {
                        Sum[Channel] += Pixel[Channel];
                    }
                }
                for Index in 0..Length {
                    if Index + Radius < Length {
                        for Channel in 0..3 {
                            Sum[Channel] += Line[Index + Radius][Channel];
                        }
                    }
                    if Index > Radius {
                        for Channel in 0..3 {
                            Sum[Channel] -= Line[Index - Radius - 1][Channel];
                        }
                    }
                    Field[Start + Index * Step] = Sum.map(|Value| Value / Span);
                }
            }
        }
    }
    Field
}

/// The 4 × 4 ordered dither: the threshold of each pixel of a tile, in sixteenths.
const Bayer: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
/// The steps of each family of colours the pictures use, darkest first: the
/// air, neutral at night and in the twilight and blue by day; gold and
/// amber; the roses of the horizon; silver white. A warm colour too dim for
/// its family takes the neutral steps the air has there.
const NeutralSteps: [u8; 25] = [
    16, 232, 233, 234, 235, 236, 237, 238, 239, 240, 241, 242, 243, 244, 245, 246, 247, 248, 249,
    250, 251, 252, 253, 254, 255,
];
const BlueSteps: [u8; 7] = [17, 18, 62, 68, 75, 117, 153];
const GoldSteps: [u8; 9] = [234, 236, 238, 240, 137, 179, 221, 223, 230];
const RoseSteps: [u8; 7] = [234, 236, 238, 240, 138, 181, 224];
const SilverSteps: [u8; 5] = [248, 250, 252, 254, 255];
/// Two coloured steps further apart than this, summed over the channels, are
/// not mixed, so that no dither sets two hues side by side: the pixel takes
/// the nearer. Two greys are not mixed either: the air of the night falls in
/// even bands. A neutral step mixes with the muted colour next to it.
const MixedApartMost: u16 = 85;
/// The colour of an entry of the 256-colour palette, from 16 on.
pub fn EntryColour(Entry: u8) -> Colour {
    if Entry >= 232 {
        return [8 + 10 * (Entry - 232); 3];
    }
    let Cube = Entry - 16;
    [Cube / 36, Cube / 6 % 6, Cube % 6].map(|Part| if Part == 0 { 0 } else { 55 + 40 * Part })
}
fn Lightness([Red, Green, Blue]: Colour) -> f32 {
    (f32::from(Red) + 2.0 * f32::from(Green) + f32::from(Blue)) / 4.0
}
/// The steps of a colour's family; `neutral` for the air of the night and the twilight.
fn Steps(Colour: Colour, Neutral: bool) -> &'static [u8] {
    let [Red, Green, Blue] = Colour.map(u16::from);
    let (Least, Most) = (Red.min(Green).min(Blue), Red.max(Green).max(Blue));
    if Least > 200 && Most - Least < 40 {
        &SilverSteps
    } else if Red > Blue + 20 {
        if Blue + 10 >= Green && Red > Green + 40 {
            &RoseSteps
        } else {
            &GoldSteps
        }
    } else if Neutral || Blue < (Red + Green) / 2 + 30 {
        &NeutralSteps
    } else {
        &BlueSteps
    }
}
/// The two neighbouring steps a colour lies between and the share of the
/// lighter, in sixteenths.
fn Pair(Colour: Colour, Neutral: bool) -> (u8, u8, u8) {
    let Steps = Steps(Colour, Neutral);
    let Light = Lightness(Colour);
    let Lights: Vec<f32> = Steps
        .iter()
        .map(|Step| Lightness(EntryColour(*Step)))
        .collect();
    if Light <= Lights[0] {
        return (Steps[0], Steps[0], 0);
    }
    for Index in 1..Steps.len() {
        if Light <= Lights[Index] {
            let (From, To) = (Steps[Index - 1], Steps[Index]);
            let Share = (Light - Lights[Index - 1]) / (Lights[Index] - Lights[Index - 1]);
            let Apart: u16 = (0..3)
                .map(|Channel| EntryColour(From)[Channel].abs_diff(EntryColour(To)[Channel]) as u16)
                .sum();
            let Coloured = From < 232 && To < 232;
            let Grey = |Entry: u8| Entry == 16 || Entry >= 232;
            let Share = if (Coloured && Apart > MixedApartMost) || (Grey(From) && Grey(To)) {
                Share.round()
            } else {
                Share
            };
            return (From, To, (Share * 16.0).round() as u8);
        }
    }
    let Last = Steps[Steps.len() - 1];
    (Last, Last, 0)
}
thread_local! {
    /// Pairs by neutrality and colour, five bits a channel: 0 is a pair not yet found.
    static PairTable: std::cell::RefCell<Vec<u32>> = std::cell::RefCell::new(vec![0; 1 << 16]);
}
/// The 256-colour palette entry of the pixel at `x`, `y`: of the two steps of
/// its family its colour lies between, the one the ordered dither chooses
/// there. `neutral` gives the air the neutral steps of the night and the
/// twilight. A pixel whose colour does not change keeps its entry.
pub fn Dithered(Colour: Colour, X: usize, Y: usize, Neutral: bool) -> u8 {
    let Key = Colour.iter().fold(usize::from(Neutral), |Key, Value| {
        Key << 5 | usize::from(Value >> 3)
    });
    let Found = PairTable.with(|Table| {
        let mut Pairs = Table.borrow_mut();
        if Pairs[Key] == 0 {
            let Centre = Colour.map(|Value| Value & !7 | 4);
            let (From, To, Share) = Pair(Centre, Neutral);
            Pairs[Key] = 1 << 24 | u32::from(From) << 16 | u32::from(To) << 8 | u32::from(Share);
        }
        Pairs[Key]
    });
    let (From, To, Share) = ((Found >> 16) as u8, (Found >> 8) as u8, Found as u8);
    if Bayer[Y % 4][X % 4] < Share {
        To
    } else {
        From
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
    fn ThePaletteDitherKeepsToTheFamiliesAndToItsPlace() {
        let Tile = |Colour: Colour, Neutral: bool| -> Vec<u8> {
            (0..16)
                .map(|Index| Dithered(Colour, Index % 4, Index / 4, Neutral))
                .collect()
        };
        // Night air takes neutral steps without a checkerboard between greys.
        let Night = Tile([20, 26, 64], true);
        assert!(
            Night.iter().all(|Entry| *Entry >= 232 || *Entry == 16),
            "{Night:?}"
        );
        assert_eq!(Tile([33, 33, 33], true), [235; 16]);
        // A muted amber between grey and gold uses both in a fixed pattern.
        let Between = Tile([148, 108, 68], true);
        assert!(
            Between.contains(&240) && Between.contains(&137),
            "{Between:?}"
        );
        assert_eq!(Tile([148, 108, 68], true), Between);
        // By day the same blue air takes the blues.
        let Day = Tile([74, 112, 196], false);
        assert!(
            Day.iter()
                .all(|Entry| [17, 18, 62, 68, 75, 117, 153].contains(Entry)),
            "{Day:?}"
        );
        // The dusk at the horizon is amber, the dawn rose, a star silver, the Moon gold.
        assert!(
            Tile([184, 126, 82], true)
                .iter()
                .any(|Entry| [137, 179].contains(Entry))
        );
        assert!(
            Tile([186, 126, 132], true)
                .iter()
                .any(|Entry| [138, 181].contains(Entry))
        );
        assert!(
            Tile([236, 236, 240], true)
                .iter()
                .all(|Entry| *Entry >= 248)
        );
        assert!(
            Tile([238, 198, 96], true)
                .iter()
                .all(|Entry| [179, 221].contains(Entry))
        );
        // Two coloured steps far apart are not mixed.
        let Apart = Tile([70, 70, 215], false);
        assert_eq!(
            Apart.iter().collect::<std::collections::HashSet<_>>().len(),
            1,
            "{Apart:?}"
        );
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
