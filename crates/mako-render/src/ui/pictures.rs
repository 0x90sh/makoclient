//! The pictures of the interface in the size a resource pack has them, and how they fill a place.
//!
//! The GUI sheet has a fixed place for each picture in the size of the game's own. A pack's finer
//! picture goes into a texture beside it; whoever draws a part of the place on the sheet then gets
//! the same part of the finer picture, and does not have to know.

use mako_assets::Image;

use super::{Color, GUI_HEIGHT, GUI_WIDTH, Ui};

/// The finer pictures lie below the last row of the GUI sheet, as far as the quads are concerned.
pub(super) const FINE_TOP: f32 = GUI_HEIGHT as f32;
/// The widest row of finer pictures.
const FINE_WIDTH: u32 = 4096;
/// 256 MiB. What is too much for that is made smaller, all pictures alike.
const MAX_FINE_ROWS: u32 = 16_384;

/// The most pieces one sprite may be drawn in. Our own limit, against packs whose tiles are next to
/// nothing: a sprite that would need more has its middle stretched.
const MOST_PIECES: f32 = 4096.0;

/// How a sprite fills a place that is not of its own size (`gui.scaling` in its `.mcmeta`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Scaling {
    #[default]
    Stretch,
    Tile {
        width: f32,
        height: f32,
    },
    NineSlice {
        width: f32,
        height: f32,
        /// Left, top, right, bottom.
        border: [f32; 4],
        stretch_inner: bool,
    },
}

/// A picture for a place on the GUI sheet.
#[derive(Debug, Clone)]
pub struct Picture {
    /// Left, top, width and height on the sheet.
    pub place: [u32; 4],
    pub image: Image,
    /// How many pixels of the image the place shows from its top left, all of them in most cases.
    pub span: [f32; 2],
    pub scaling: Scaling,
    /// The frames of an animated picture; `image` is the first one it shows.
    pub motion: Option<Motion>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Motion {
    pub frames: Vec<Image>,
    /// Which frame comes next, and for how many ticks.
    pub order: Vec<(usize, u32)>,
}

impl Motion {
    /// The frame at this tick.
    fn frame(order: &[(usize, u32)], ticks: u64) -> usize {
        let round: u64 = order.iter().map(|&(_, time)| u64::from(time)).sum();
        let mut left = ticks % round.max(1);
        for &(frame, time) in order {
            match left.checked_sub(u64::from(time)) {
                Some(rest) => left = rest,
                None => return frame,
            }
        }
        0
    }
}

impl Picture {
    /// The whole image for a place.
    pub fn new(place: [u32; 4], image: Image) -> Self {
        Self {
            place,
            span: [image.width as f32, image.height as f32],
            image,
            scaling: Scaling::Stretch,
            motion: None,
        }
    }

    /// How many pixels it takes with all of its frames.
    pub fn pixels(&self) -> usize {
        let frames = self.motion.iter().flat_map(|motion| &motion.frames);
        let images = std::iter::once(&self.image).chain(frames);
        images.map(|image| image.rgba.len() / 4).sum()
    }

    /// Whether it has more than `times` pixels for one of its place, across or down.
    pub fn is_finer_than(&self, times: u32) -> bool {
        let [_, _, w, h] = self.place.map(|side| (side * times) as f32);
        self.span[0] > w || self.span[1] > h
    }

    /// Half as fine.
    pub fn halve(&mut self) {
        let half = |image: &mut Image| {
            *image = resized(image, image.width.div_ceil(2), image.height.div_ceil(2));
        };
        let before = [self.image.width, self.image.height];
        half(&mut self.image);
        for (i, now) in [self.image.width, self.image.height]
            .into_iter()
            .enumerate()
        {
            self.span[i] *= now as f32 / before[i] as f32;
        }
        let frames = self.motion.iter_mut().flat_map(|motion| &mut motion.frames);
        frames.for_each(half);
    }

    /// What goes into the texture beside the sheet: nothing, the finer picture, or every frame.
    fn beside_the_sheet(&self) -> Vec<&Image> {
        let size = [self.place[2] as f32, self.place[3] as f32];
        match &self.motion {
            Some(motion) => motion.frames.iter().filter(|f| is_whole(f)).collect(),
            None if self.span == size => Vec::new(),
            None => vec![&self.image],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Entry {
    place: [f32; 4],
    /// Where the picture lies if it is not on the sheet, in the coordinates of the quads.
    fine: Option<[f32; 4]>,
    scaling: Scaling,
    motion: Option<Frames>,
}

/// Where the frames of an animated picture lie, and their order.
#[derive(Debug, Clone, PartialEq)]
struct Frames {
    places: Vec<[f32; 4]>,
    order: Vec<(usize, u32)>,
}

impl Entry {
    /// Shows the frame of this tick; whether that is another one than before.
    fn show(&mut self, ticks: u64) -> bool {
        let Some(Frames { places, order }) = &self.motion else {
            return false;
        };
        let now = places.get(Motion::frame(order, ticks)).copied();
        std::mem::replace(&mut self.fine, now) != now
    }
}

/// Which picture stands at each place of the GUI sheet.
#[derive(Debug, Clone, Default)]
pub struct Pictures {
    entries: Vec<Entry>,
    /// For each row of the sheet the columns a picture takes, from and to, and its entry from 1.
    rows: Vec<Vec<[u16; 3]>>,
    /// Whether a picture is not on the sheet; without one no quad has to be looked up.
    any_fine: bool,
    /// Whether a sprite is not simply stretched.
    any_scaled: bool,
}

/// The finer pictures in one texture.
#[derive(Debug, Default)]
pub(crate) struct FineSheet {
    pub width: u32,
    pub height: u32,
    pub parts: Vec<([u32; 2], Image)>,
}

/// `image` in `width` by `height`, each pixel the nearest one. The image must not be empty.
pub fn resized(image: &Image, width: u32, height: u32) -> Image {
    sampled(
        image,
        [image.width as f32, image.height as f32],
        width,
        height,
    )
}

/// What the picture shows at its place, in the size of the place.
pub(crate) fn shown_at(picture: &Picture, width: u32, height: u32) -> Image {
    sampled(&picture.image, picture.span, width, height)
}

fn sampled(image: &Image, span: [f32; 2], width: u32, height: u32) -> Image {
    if (image.width, image.height) == (width, height) && span == [width as f32, height as f32] {
        return image.clone();
    }
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    let nearest = |at: u32, of: u32, span: f32, size: u32| {
        let middle = (at as f32 + 0.5) / of as f32 * span;
        (middle as usize).min(size as usize - 1)
    };
    for y in 0..height {
        let row = nearest(y, height, span[1], image.height) * image.width as usize;
        for x in 0..width {
            let from = (row + nearest(x, width, span[0], image.width)) * 4;
            rgba.extend_from_slice(&image.rgba[from..from + 4]);
        }
    }
    Image {
        width,
        height,
        rgba,
    }
}

pub(crate) fn is_whole(image: &Image) -> bool {
    image.width > 0
        && image.height > 0
        && image.rgba.len() == image.width as usize * image.height as usize * 4
}

/// Rows of pictures, tallest first; `None` when they need more than `rows`.
fn shelves(sizes: &[(u32, u32)], width: u32, rows: u32) -> Option<(Vec<[u32; 2]>, u32)> {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|&index| std::cmp::Reverse(sizes[index].1));
    let mut places = vec![[0; 2]; sizes.len()];
    let (mut left, mut top, mut tall) = (0, 0, 0);
    for index in order {
        let (w, h) = sizes[index];
        if left + w > width {
            (left, top, tall) = (0, top + tall, 0);
        }
        if w > width || top + h > rows {
            return None;
        }
        places[index] = [left, top];
        left += w;
        tall = tall.max(h);
    }
    Some((places, top + tall))
}

impl Pictures {
    /// Sorts the pictures: those in the game's size stay on the sheet, the others get a place in the
    /// texture beside it. `limit` is the longest side a texture can have.
    pub(crate) fn new<'a>(
        pictures: impl IntoIterator<Item = &'a Picture>,
        limit: u32,
    ) -> (Self, FineSheet) {
        let (width, rows) = (FINE_WIDTH.min(limit), MAX_FINE_ROWS.min(limit));
        let pictures: Vec<&Picture> = pictures
            .into_iter()
            .filter(|picture| {
                let [x, y, w, h] = picture.place;
                let inside = w > 0 && h > 0 && x + w <= GUI_WIDTH && y + h <= GUI_HEIGHT;
                inside && is_whole(&picture.image)
            })
            .take(usize::from(u16::MAX) - 1)
            .collect();
        let images: Vec<Vec<&Image>> = pictures.iter().map(|p| p.beside_the_sheet()).collect();
        let mut sizes: Vec<(u32, u32)> = images
            .iter()
            .flatten()
            .map(|image| (image.width, image.height))
            .collect();
        let (places, height) = loop {
            if let Some(found) = shelves(&sizes, width, rows) {
                break found;
            }
            for (w, h) in &mut sizes {
                (*w, *h) = (w.div_ceil(2), h.div_ceil(2));
            }
        };
        let mut sheet = FineSheet {
            width,
            height,
            parts: Vec::with_capacity(sizes.len()),
        };
        let mut all = Self {
            entries: Vec::with_capacity(pictures.len()),
            rows: vec![Vec::new(); GUI_HEIGHT as usize],
            any_fine: !sizes.is_empty(),
            any_scaled: pictures.iter().any(|p| p.scaling != Scaling::Stretch),
        };
        let mut placed = sizes.into_iter().zip(places);
        for (picture, images) in pictures.iter().zip(images) {
            let mut beside = Vec::with_capacity(images.len());
            for image in images {
                let Some(((w, h), [x, y])) = placed.next() else {
                    break;
                };
                // A whole frame, or as much of the picture as the place shows.
                let part = |of: u32, span: f32, size: u32| match picture.motion {
                    Some(_) => of as f32,
                    None => of as f32 / size as f32 * span,
                };
                beside.push([
                    x as f32,
                    y as f32 + FINE_TOP,
                    part(w, picture.span[0], image.width),
                    part(h, picture.span[1], image.height),
                ]);
                sheet.parts.push(([x, y], resized(image, w, h)));
            }
            let [x, y, w, h] = picture.place;
            let mut entry = Entry {
                place: picture.place.map(|v| v as f32),
                fine: beside.first().copied(),
                scaling: picture.scaling,
                motion: None,
            };
            if let Some(motion) = &picture.motion {
                entry.motion = Some(Frames {
                    places: beside,
                    order: motion.order.clone(),
                });
            }
            entry.show(0);
            all.entries.push(entry);
            let number = all.entries.len() as u16;
            for row in &mut all.rows[y as usize..(y + h) as usize] {
                row.push([x as u16, (x + w) as u16, number]);
            }
        }
        (all, sheet)
    }

    fn at(&self, x: f32, y: f32) -> Option<&Entry> {
        if self.entries.is_empty() || !(0.0..GUI_WIDTH as f32).contains(&x) {
            return None;
        }
        let column = x as u16;
        let row = self.rows.get(y.max(0.0) as usize)?;
        let &[_, _, number] = row
            .iter()
            .rev()
            .find(|&&[from, to, _]| (from..to).contains(&column))?;
        self.entries.get(usize::from(number).checked_sub(1)?)
    }

    /// The same for the corners of an upright rectangle in any turn.
    pub(super) fn corners(&self, uv: &[[f32; 2]; 4]) -> [[f32; 2]; 4] {
        let [u0, v0, u1, v1] = self.part([uv[0][0], uv[0][1], uv[2][0], uv[2][1]]);
        // The corners between lie on the two sides of these.
        uv.map(|[u, v]| {
            let u = if u == uv[0][0] { u0 } else { u1 };
            [u, if v == uv[0][1] { v0 } else { v1 }]
        })
    }

    /// The part `[u0, v0, u1, v1]` of the sheet, or the same part of the finer picture there.
    pub(super) fn part(&self, part: [f32; 4]) -> [f32; 4] {
        if !self.any_fine {
            return part;
        }
        // The middle: a mirrored part starts at its right side.
        let (x, y) = ((part[0] + part[2]) / 2.0, (part[1] + part[3]) / 2.0);
        let Some(entry) = self.at(x, y) else {
            return part;
        };
        let Some([fx, fy, fw, fh]) = entry.fine else {
            return part;
        };
        let [px, py, pw, ph] = entry.place;
        let across = |u: f32| fx + (u - px) / pw * fw;
        let down = |v: f32| fy + (v - py) / ph * fh;
        [
            across(part[0]),
            down(part[1]),
            across(part[2]),
            down(part[3]),
        ]
    }

    /// How `src` fills a place, if it is a whole sprite that is not simply stretched.
    pub(super) fn scaling(&self, src: [f32; 4]) -> Option<Scaling> {
        if !self.any_scaled {
            return None;
        }
        let entry = self.at(src[0] + src[2] / 2.0, src[1] + src[3] / 2.0)?;
        let whole = entry.place == src && entry.scaling != Scaling::Stretch;
        whole.then_some(entry.scaling)
    }
}

/// How many pieces one side has when what is between the borders is repeated.
fn piece_count(length: f32, nominal: f32, borders: [f32; 2]) -> f32 {
    let [first, last] = borders.map(|border| border.min(length / 2.0));
    let (room, inner) = (length - first - last, nominal - first - last);
    let repeated = room > 0.0 && inner > 0.0;
    2.0 + if repeated { (room / inner).ceil() } else { 0.0 }
}

/// The pieces of one side: where each starts and how long it is, on the screen and in the sprite.
fn pieces(length: f32, nominal: f32, [first, last]: [f32; 2], stretch: bool) -> Vec<[f32; 4]> {
    // Borders that do not fit take half of the place each.
    let first = first.min(length / 2.0);
    let last = last.min(length / 2.0);
    let mut out = Vec::new();
    if first > 0.0 {
        out.push([0.0, first, 0.0, first]);
    }
    let (room, inner) = (length - first - last, nominal - first - last);
    if room > 0.0 && inner > 0.0 {
        if stretch {
            out.push([first, room, first, inner]);
        } else {
            let mut done = 0.0;
            while done < room {
                let long = inner.min(room - done);
                out.push([first + done, long, first, long]);
                done += inner;
            }
        }
    }
    if last > 0.0 {
        out.push([length - last, last, nominal - last, last]);
    }
    out
}

impl Ui {
    /// Takes over the pictures of the interface as the renderer sorted them.
    pub(crate) fn set_pictures(&mut self, pictures: Pictures) {
        self.pictures = pictures;
        // What was kept from the last frames shows the old ones.
        self.generation = self.generation.wrapping_add(1);
    }

    /// Shows the frames of animated pictures that belong to this tick.
    pub fn set_picture_ticks(&mut self, ticks: u64) {
        let mut moved = false;
        for entry in &mut self.pictures.entries {
            moved |= entry.show(ticks);
        }
        if moved {
            self.generation = self.generation.wrapping_add(1);
        }
    }

    /// Fills a place with a whole sprite the way its file wants it: repeated, or with borders that
    /// keep their size.
    pub(super) fn fitted_sprite(
        &mut self,
        (x, y, w, h): (f32, f32, f32, f32),
        src: [f32; 4],
        scaling: Scaling,
        tint: Color,
    ) {
        let (nominal, borders, stretch) = match scaling {
            Scaling::Stretch => return self.sprite_part(x, y, w, h, src, tint),
            Scaling::Tile { width, height } => ([width, height], [0.0; 4], false),
            Scaling::NineSlice {
                width,
                height,
                border,
                stretch_inner,
            } => ([width, height], border, stretch_inner),
        };
        if !(w > 0.0 && h > 0.0 && nominal[0] >= 1.0 && nominal[1] >= 1.0) {
            return;
        }
        // A sprite of its own size is drawn in one piece.
        if [w, h] == nominal {
            return self.sprite_part(x, y, w, h, src, tint);
        }
        let (across, down) = ([borders[0], borders[2]], [borders[1], borders[3]]);
        let count = piece_count(w, nominal[0], across) * piece_count(h, nominal[1], down);
        let stretch = stretch || count > MOST_PIECES;
        let columns = pieces(w, nominal[0], across, stretch);
        let rows = pieces(h, nominal[1], down, stretch);
        let (wide, high) = (src[2] / nominal[0], src[3] / nominal[1]);
        for [dy, dh, sv, sh] in rows {
            for &[dx, dw, su, sw] in &columns {
                let part = [src[0] + su * wide, src[1] + sv * high, sw * wide, sh * high];
                self.sprite_part(x + dx, y + dy, dw, dh, part, tint);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32) -> Image {
        let pixel = |i: u32| [(i % width) as u8, (i / width) as u8, 7, 255];
        Image {
            width,
            height,
            rgba: (0..width * height).flat_map(pixel).collect(),
        }
    }

    fn picture(place: [u32; 4], width: u32, height: u32) -> Picture {
        Picture::new(place, image(width, height))
    }

    #[test]
    fn a_part_of_the_sheet_leads_to_the_same_part_of_the_finer_picture() {
        let pictures = [
            picture([10, 20, 16, 16], 16, 16),
            picture([30, 20, 16, 8], 64, 32),
            picture([60, 20, 8, 8], 12, 12),
        ];
        let (all, sheet) = Pictures::new(&pictures, 8192);
        assert_eq!(all.part([10.0, 20.0, 26.0, 36.0]), [10.0, 20.0, 26.0, 36.0]);
        assert_eq!(all.part([0.0, 0.0, 5.0, 5.0]), [0.0, 0.0, 5.0, 5.0]);
        assert_eq!(sheet.parts.len(), 2);
        let [x, y] = sheet.parts[0].0.map(|v| v as f32);
        let whole = [x, y + FINE_TOP, x + 64.0, y + FINE_TOP + 32.0];
        assert_eq!(all.part([30.0, 20.0, 46.0, 28.0]), whole);
        // The lower right quarter, and the same mirrored.
        let part = all.part([38.0, 24.0, 46.0, 28.0]);
        assert_eq!(part, [x + 32.0, y + FINE_TOP + 16.0, whole[2], whole[3]]);
        let turned = all.part([46.0, 24.0, 38.0, 28.0]);
        assert_eq!(turned, [part[2], part[1], part[0], part[3]]);
    }

    #[test]
    fn the_later_of_two_pictures_on_one_place_is_shown() {
        let under = picture([0, 0, 8, 8], 16, 16);
        let over = picture([4, 4, 8, 8], 24, 24);
        let (all, sheet) = Pictures::new(&[under, over], 8192);
        let size = |x: f32, y: f32| {
            let [left, top, right, bottom] = all.part([x, y, x + 1.0, y + 1.0]);
            [right - left, bottom - top]
        };
        assert_eq!(sheet.parts.len(), 2);
        assert_eq!(size(1.0, 1.0), [2.0, 2.0]);
        assert_eq!(size(6.0, 6.0), [3.0, 3.0]);
        assert_eq!(size(10.0, 10.0), [3.0, 3.0]);
        assert_eq!(size(14.0, 1.0), [1.0, 1.0]);
    }

    #[test]
    fn an_animated_picture_shows_its_frames_in_order() {
        let moving = Picture {
            motion: Some(Motion {
                frames: vec![image(4, 4), image(4, 4), image(4, 4)],
                order: vec![(2, 3), (0, 1), (1, 2)],
            }),
            ..picture([0, 0, 4, 4], 4, 4)
        };
        let still = picture([10, 0, 4, 4], 4, 4);
        let mut ui = Ui::new();
        ui.set_pictures(Pictures::new(&[moving, still], 8192).0);
        let lefts: Vec<f32> = (0..7)
            .map(|ticks| {
                ui.set_picture_ticks(ticks);
                ui.pictures.part([0.0, 0.0, 4.0, 4.0])[0]
            })
            .collect();
        assert_eq!(lefts, [8.0, 8.0, 8.0, 0.0, 4.0, 4.0, 8.0]);
        assert_eq!(
            ui.pictures.part([10.0, 0.0, 14.0, 4.0])[1],
            0.0,
            "on the sheet"
        );
    }

    #[test]
    fn half_as_fine_shows_the_same_part() {
        let mut part = Picture {
            span: [6.0, 8.0],
            motion: Some(Motion {
                frames: vec![image(16, 8), image(16, 8)],
                order: vec![(0, 1), (1, 1)],
            }),
            ..picture([0, 0, 3, 4], 7, 8)
        };
        assert_eq!(part.pixels(), 7 * 8 + 2 * 16 * 8);
        assert!(part.is_finer_than(1) && !part.is_finer_than(2));
        part.halve();
        assert_eq!([part.image.width, part.image.height], [4, 4]);
        assert_eq!(part.span, [6.0 * (4.0 / 7.0), 4.0]);
        assert_eq!(part.pixels(), 4 * 4 + 2 * 8 * 4);
    }

    #[test]
    fn huge_packs_are_made_smaller_until_they_fit() {
        let pictures: Vec<Picture> = (0..6)
            .map(|index| picture([index * 100, 0, 64, 64], 256, 256))
            .collect();
        let (all, sheet) = Pictures::new(&pictures, 512);
        assert!(sheet.width <= 512 && sheet.height <= 512);
        assert_eq!(sheet.parts.len(), 6);
        assert_eq!(sheet.parts[0].1.width, 128, "half as fine");
        let fine = all.part([0.0, 0.0, 64.0, 64.0]);
        assert_eq!(fine[2] - fine[0], 128.0);
        for (index, ([x, y], part)) in sheet.parts.iter().enumerate() {
            assert!(x + part.width <= sheet.width && y + part.height <= sheet.height);
            for ([a, b], other) in &sheet.parts[..index] {
                let apart = x + part.width <= *a || a + other.width <= *x;
                assert!(apart || y + part.height <= *b || b + other.height <= *y);
            }
        }
    }

    #[test]
    fn broken_pictures_are_left_out() {
        let mut broken = picture([0, 0, 4, 4], 8, 8);
        broken.image.rgba.pop();
        let outside = picture([GUI_WIDTH - 2, 0, 4, 4], 8, 8);
        let empty = picture([0, 0, 4, 4], 0, 8);
        let (all, sheet) = Pictures::new(&[broken, outside, empty], 8192);
        assert!(all.entries.is_empty() && sheet.parts.is_empty());
    }

    #[test]
    fn resizing_takes_the_nearest_pixel() {
        let small = resized(&image(4, 4), 2, 2);
        assert_eq!(&small.rgba[..8], [1, 1, 7, 255, 3, 1, 7, 255]);
        let large = resized(&image(2, 1), 6, 1);
        let reds: Vec<u8> = large.rgba.chunks(4).map(|p| p[0]).collect();
        assert_eq!(reds, [0, 0, 0, 1, 1, 1]);
    }

    #[test]
    fn a_side_keeps_its_borders_and_repeats_what_is_between() {
        assert_eq!(
            pieces(20.0, 10.0, [2.0, 3.0], false),
            [
                [0.0, 2.0, 0.0, 2.0],
                [2.0, 5.0, 2.0, 5.0],
                [7.0, 5.0, 2.0, 5.0],
                [12.0, 5.0, 2.0, 5.0],
                [17.0, 3.0, 7.0, 3.0],
            ]
        );
        assert_eq!(
            pieces(20.0, 10.0, [2.0, 3.0], true)[1],
            [2.0, 15.0, 2.0, 5.0]
        );
        assert_eq!(
            pieces(4.0, 10.0, [3.0, 3.0], false),
            [[0.0, 2.0, 0.0, 2.0], [2.0, 2.0, 8.0, 2.0]]
        );
        assert_eq!(pieces(7.0, 5.0, [0.0, 0.0], false).len(), 2);
    }

    /// The real 32 high toast is the sprite's rows from the top and then its last four (run
    /// 50994930648, frames `play_140` and `play_160`).
    #[test]
    fn borders_too_high_for_the_place_leave_the_top_of_the_sprite() {
        let rows = pieces(32.0, 64.0, [30.0, 4.0], false);
        for [to, length, from, taken] in rows {
            assert_eq!(length, taken);
            assert_eq!(from, if to < 28.0 { to } else { to + 32.0 });
        }
    }

    /// Without a limit the first never ends: its middle is 0.00000095 wide, and adding that to the
    /// 2.9 that are filled after three million pieces changes nothing. The second is a tile of one
    /// pixel over a 4K screen, 8.3 million pieces in every frame.
    #[test]
    fn tiles_that_are_next_to_nothing_are_stretched() {
        let white = [1.0; 4];
        let sprite = [0.0, 0.0, 10.0, 10.0];
        let draw = |scaling: Scaling, w: f32, h: f32| {
            let mut ui = Ui::new();
            ui.begin(3840, 2160, 1.0);
            ui.fitted_sprite((0.0, 0.0, w, h), sprite, scaling, white);
            ui.quads.len()
        };
        let slices = |width: f32, height: f32, border: [f32; 4]| Scaling::NineSlice {
            width,
            height,
            border,
            stretch_inner: false,
        };
        let thin = slices(10.0, 10.0, [5.0, 0.0, 4.999_999, 0.0]);
        assert_eq!(draw(thin, 200.0, 10.0), 3, "two borders and the middle");
        let flat = slices(10.0, 10.0, [0.0, 5.0, 0.0, 4.999_999]);
        assert_eq!(draw(flat, 10.0, 200.0), 3);
        let tile = Scaling::Tile {
            width: 1.0,
            height: 1.0,
        };
        assert_eq!(draw(tile, 3840.0, 2160.0), 1);
        // As many as may be, and one row more.
        assert_eq!(draw(tile, 62.0, 62.0), 62 * 62);
        assert_eq!(draw(tile, 62.0, 63.0), 1);
    }

    #[test]
    fn whole_sprites_are_fitted_and_parts_are_not() {
        let mut ui = Ui::new();
        ui.begin(200, 100, 1.0);
        let button = Picture {
            scaling: Scaling::NineSlice {
                width: 20.0,
                height: 10.0,
                border: [2.0; 4],
                stretch_inner: false,
            },
            ..picture([0, 0, 20, 10], 40, 20)
        };
        ui.set_pictures(Pictures::new(&[button], 8192).0);
        let white = [1.0; 4];
        ui.sprite(0.0, 0.0, 30.0, 10.0, [0.0, 0.0, 20.0, 10.0], white);
        assert_eq!(ui.quads.len(), 3 * 4, "two tiles between the borders");
        ui.sprite(0.0, 0.0, 20.0, 10.0, [0.0, 0.0, 20.0, 10.0], white);
        assert_eq!(ui.quads.len(), 13, "its own size in one piece");
        ui.sprite(0.0, 0.0, 30.0, 10.0, [0.0, 0.0, 10.0, 10.0], white);
        assert_eq!(ui.quads.len(), 14, "a part of it");
    }
}
