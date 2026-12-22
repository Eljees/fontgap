//! Which characters a font can show.

use ttf_parser::{Face, OutlineBuilder};

pub struct Font {
    pub name: String,
    data: Vec<u8>,
    index: u32,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Has {
    Yes,
    No,
    /// The font has a place for it, but nothing is drawn there
    Empty,
}

struct Nothing;
impl OutlineBuilder for Nothing {
    fn move_to(&mut self, _: f32, _: f32) {}
    fn line_to(&mut self, _: f32, _: f32) {}
    fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
    fn close(&mut self) {}
}

impl Font {
    pub fn new(name: &str, data: Vec<u8>) -> Result<Font, String> {
        if data.starts_with(b"wOF") {
            return Err("is a web font (WOFF). Give the .ttf or .otf that it was made from".into());
        }
        Face::parse(&data, 0).map_err(|e| format!("is not a font that can be read: {e}"))?;
        Ok(Font { name: name.into(), data, index: 0 })
    }

    pub fn has(&self, chars: &[char]) -> Vec<Has> {
        let face = Face::parse(&self.data, self.index).expect("was read before");
        let tables = face.tables();
        let outlines = tables.glyf.is_some() || tables.cff.is_some();
        chars
            .iter()
            .map(|c| match face.glyph_index(*c) {
                None => Has::No,
                Some(g) if g.0 == 0 => Has::No,
                Some(g) => {
                    let drawn = !outlines
                        || invisible(*c)
                        || face.outline_glyph(g, &mut Nothing).is_some()
                        || face.is_color_glyph(g)
                        || face.glyph_raster_image(g, u16::MAX).is_some()
                        || face.glyph_svg_image(g).is_some();
                    if drawn {
                        Has::Yes
                    } else {
                        Has::Empty
                    }
                }
            })
            .collect()
    }
}

/// Nothing is drawn for these in any font
fn invisible(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{ad}' | '\u{115f}' | '\u{1160}' | '\u{3164}' | '\u{2800}')
}

/// Characters that only steer the others. A program does not look for them in the font.
pub fn steers(c: char) -> bool {
    c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{61c}')
}
