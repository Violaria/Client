//! A Recipe's avatar as terminal cells: each cell shows two pixels, one above
//! the other, as an upper half block in the colour of the upper pixel on the
//! colour of the lower one.
use crate::{
    Present::Depth,
    Transport::{Failure, Result},
};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};

/// The side an avatar is kept at once decoded: larger images are scaled down.
const KeptSide: u32 = 64;

/// The pixels of an avatar, row by row, with their opacity.
pub struct Picture {
    pub Width: u32,
    pub Height: u32,
    Pixels: Vec<[u8; 4]>,
}
/// Decodes an avatar the Host accepts: PNG, JPEG or WebP.
pub fn Decode(Bytes: &[u8]) -> Result<Picture> {
    let Image = image::load_from_memory(Bytes)
        .map_err(|Error| Failure::New("Recipe.AvatarInvalid", Error.to_string()))?;
    let Image = if Image.width() > KeptSide || Image.height() > KeptSide {
        Image.resize(KeptSide, KeptSide, image::imageops::FilterType::Triangle)
    } else {
        Image
    };
    let Rgba = Image.to_rgba8();
    Ok(Picture {
        Width: Rgba.width(),
        Height: Rgba.height(),
        Pixels: Rgba.pixels().map(|Pixel| Pixel.0).collect(),
    })
}
impl Picture {
    /// The colour of a pixel of the picture scaled to `Columns` by `Rows`
    /// pixels: the average of the pixels it covers, over the ground where they
    /// are partly clear; none where they are mostly clear.
    fn Sample(
        &self,
        Column: u32,
        Row: u32,
        Columns: u32,
        Rows: u32,
        Ground: [u8; 3],
    ) -> Option<[u8; 3]> {
        let Span = |At: u32, Of: u32, Side: u32| {
            let Start = At * Side / Of;
            let End = ((At + 1) * Side).div_ceil(Of).max(Start + 1).min(Side);
            Start..End
        };
        let mut Sum = [0.0_f32; 3];
        let mut Opacity = 0.0_f32;
        let mut Count = 0.0_f32;
        for Y in Span(Row, Rows, self.Height) {
            for X in Span(Column, Columns, self.Width) {
                let [R, G, B, A] = self.Pixels[(Y * self.Width + X) as usize];
                let Alpha = f32::from(A) / 255.0;
                for (Index, Value) in [R, G, B].into_iter().enumerate() {
                    Sum[Index] += f32::from(Value) * Alpha;
                }
                Opacity += Alpha;
                Count += 1.0;
            }
        }
        if Count == 0.0 || Opacity / Count < 0.5 {
            return None;
        }
        let Covered = Opacity / Count;
        Some([0, 1, 2].map(|Index| {
            let Own = Sum[Index] / Opacity;
            (Own * Covered + f32::from(Ground[Index]) * (1.0 - Covered)).round() as u8
        }))
    }
    /// Draws the picture into an area: as wide as the area and twice as many
    /// pixels high as it has rows. Clear pixels leave the cell's background.
    pub fn Draw(&self, Buffer: &mut Buffer, Area: Rect, Ground: [u8; 3], Depth: Depth) {
        let (Columns, Rows) = (u32::from(Area.width), u32::from(Area.height) * 2);
        if Columns == 0 || Rows == 0 || self.Width == 0 || self.Height == 0 {
            return;
        }
        let Shown = |Colour: [u8; 3]| match Depth {
            Depth::Full => Color::Rgb(Colour[0], Colour[1], Colour[2]),
            Depth::Indexed => Color::Indexed(crate::Canvas::Entry(Colour)),
        };
        for Row in 0..u32::from(Area.height) {
            for Column in 0..Columns {
                let Upper = self.Sample(Column, Row * 2, Columns, Rows, Ground);
                let Lower = self.Sample(Column, Row * 2 + 1, Columns, Rows, Ground);
                let Position = (Area.x + Column as u16, Area.y + Row as u16);
                let Some(Cell) = Buffer.cell_mut(Position) else {
                    continue;
                };
                match (Upper, Lower) {
                    (Some(Upper), Some(Lower)) => {
                        Cell.set_char('▀').set_fg(Shown(Upper)).set_bg(Shown(Lower));
                    }
                    (Some(Upper), None) => {
                        Cell.set_char('▀').set_fg(Shown(Upper));
                    }
                    (None, Some(Lower)) => {
                        Cell.set_char('▄').set_fg(Shown(Lower));
                    }
                    (None, None) => {}
                }
            }
        }
    }
}
