use super::*;
use std::sync::Arc;

pub type Point = [f32; 2];

#[derive(Clone)]
pub enum Edit {
    Crop(Point, Point),
    Rotate,
    Pen(Vec<Point>, [u8; 4], f32),
    Text(Point, String, [u8; 4], f32),
    Stamp(Point, Arc<RgbaImage>, f32),
}

#[derive(Default)]
pub struct Scene {
    pub edits: Vec<Arc<Edit>>,
    pub redo: Vec<Arc<Edit>>,
}

impl Scene {
    pub fn push(&mut self, edit: Edit) {
        self.redo.clear();
        self.edits.push(Arc::new(edit));
    }

    pub fn undo(&mut self, redo: bool) {
        let (from, to) = if redo { (&mut self.redo, &mut self.edits) } else { (&mut self.edits, &mut self.redo) };
        if let Some(item) = from.pop() { to.push(item); }
    }
}

fn pen(canvas: &mut RgbaImage, points: &[Point], color: [u8; 4], width: f32) {
    let (w, h) = canvas.dimensions();
    let radius = (width * w as f32 * 0.5).max(0.5);
    let xy = |[x, y]: Point| (x * w as f32, y * h as f32);
    let Some(&first) = points.first() else { return };
    let (mut x, mut y) = xy(first);
    for &p in points {
        let (u, v) = xy(p);
        let (dx, dy) = (u - x, v - y);
        let length = (dx * dx + dy * dy).max(f32::EPSILON);
        for j in (y.min(v) - radius) as u32..((y.max(v) + radius).ceil() as u32).min(h) {
            for i in (x.min(u) - radius) as u32..((x.max(u) + radius).ceil() as u32).min(w) {
                let (a, b) = (i as f32 + 0.5 - x, j as f32 + 0.5 - y);
                let t = ((a * dx + b * dy) / length).clamp(0., 1.);
                let d = ((a - t * dx).powi(2) + (b - t * dy).powi(2)).sqrt();
                if d <= radius + 0.5 {
                    let pixel = canvas.get_pixel_mut(i, j);
                    let alpha = (radius + 0.5 - d).min(1.);
                    for k in 0..3 {
                        pixel[k] = (pixel[k] as f32 * (1. - alpha) + color[k] as f32 * alpha).round() as u8;
                    }
                }
            }
        }
        (x, y) = (u, v);
    }
}

fn label(text: &str, color: [u8; 4], height: i32, width: i32) -> Option<RgbaImage> {
    use windows_sys::Win32::Graphics::Gdi::*;
    use std::ptr::null_mut;
    let text: Vec<u16> = text.encode_utf16().take(256).collect();
    let name: Vec<_> = "Segoe UI".encode_utf16().chain([0]).collect();
    let mut info = BITMAPINFO::default();
    let height = height.clamp(1, 512);
    let width = width.clamp(1, 8192);
    let h = height * 2;
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = width;
    info.bmiHeader.biHeight = -h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() { return None; }
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let font = CreateFontW(-height, 0, 0, 0, 700, 0, 0, 0, DEFAULT_CHARSET as u32,
            0, 0, ANTIALIASED_QUALITY as u32, 0, name.as_ptr());
        let mut result = None;
        if !font.is_null() && !bitmap.is_null() && !bits.is_null() {
            std::ptr::write_bytes(bits.cast::<u8>(), 0, (width * h * 4) as usize);
            let old = SelectObject(dc, bitmap);
            let prev = SelectObject(dc, font);
            SetTextColor(dc, 0xffffff);
            SetBkColor(dc, 0);
            let mut size = windows_sys::Win32::Foundation::SIZE::default();
            let count = text.len() as i32;
            if GetTextExtentPoint32W(dc, text.as_ptr(), count, &mut size) != 0
                && TextOutW(dc, 0, 0, text.as_ptr(), count) != 0 {
                GdiFlush();
                let data = std::slice::from_raw_parts(bits.cast::<u8>(), (width * h * 4) as usize);
                result = Some(RgbaImage::from_fn(size.cx.clamp(1, width) as u32, size.cy.clamp(1, h) as u32, |x, y| {
                    let alpha = data[((y * width as u32 + x) * 4) as usize];
                    Rgba([color[0], color[1], color[2], alpha])
                }));
            }
            SelectObject(dc, prev);
            SelectObject(dc, old);
        }
        if !font.is_null() { DeleteObject(font); }
        if !bitmap.is_null() { DeleteObject(bitmap); }
        DeleteDC(dc);
        result
    }
}

fn render(mut canvas: RgbaImage, edits: &[Arc<Edit>]) -> Option<RgbaImage> {
    let (width, height) = canvas.dimensions();
    let (w, h) = (width as f32, height as f32);
    let place = |canvas: &mut RgbaImage, [x, y]: Point, stamp: &RgbaImage| {
        let left = (x * w - stamp.width() as f32 * 0.5).clamp(0., (w - stamp.width() as f32).max(0.));
        let top = (y * h - stamp.height() as f32 * 0.5).clamp(0., (h - stamp.height() as f32).max(0.));
        imageops::overlay(canvas, stamp, left.round() as i64, top.round() as i64);
    };
    let mut edits = edits.iter().peekable();
    while let Some(edit) = edits.next() {
        match edit.as_ref() {
            Edit::Crop([x, y], [u, v]) => {
                let left = (x.min(*u) * w) as u32;
                let top = (y.min(*v) * h) as u32;
                let right = ((x.max(*u) * w).ceil() as u32).min(width);
                let bottom = ((y.max(*v) * h).ceil() as u32).min(height);
                if right <= left || bottom <= top { continue; }
                let crop = imageops::crop_imm(&canvas, left, top, right - left, bottom - top).to_image();
                canvas = empty_canvas((width, height), background(&crop));
                put(&mut canvas, &crop, imageops::FilterType::Triangle);
            }
            Edit::Rotate => {
                let mut turns = 1;
                while edits.next_if(|edit| matches!(edit.as_ref(), Edit::Rotate)).is_some() {
                    turns += 1;
                }
                let turned = match turns % 4 {
                    0 => continue,
                    1 => imageops::rotate90(&canvas),
                    2 => {
                        imageops::rotate180_in_place(&mut canvas);
                        continue;
                    }
                    _ => imageops::rotate270(&canvas),
                };
                canvas = empty_canvas((width, height), background(&turned));
                put(&mut canvas, &turned, imageops::FilterType::Triangle);
            }
            Edit::Pen(points, color, size) => pen(&mut canvas, points, *color, *size),
            Edit::Text(at, text, color, size) => {
                let text = label(text, *color, (w * size).round() as i32, width as i32 * 4)?;
                let text = if text.width() > width {
                    let height = (text.height() * width / text.width()).max(1);
                    super::super::resize_transparent(text, width, height)
                } else { text };
                place(&mut canvas, *at, &text);
            }
            Edit::Stamp(at, stamp, size) => {
                let side = w * size / stamp.width().max(stamp.height()).max(1) as f32;
                let part = |n: u32| (n as f32 * side).round().max(1.) as u32;
                let resized = super::super::resize_transparent((**stamp).clone(), part(stamp.width()), part(stamp.height()));
                place(&mut canvas, *at, &resized);
            }
        }
    }
    Some(canvas)
}

pub fn draft(base: RgbaImage, edits: &[Arc<Edit>]) -> Option<Frame> {
    Some(frame(Frame::new(render(base, edits)?)))
}

pub fn finish(path: &Path, edits: &[Arc<Edit>], to: &Path) -> Option<Ready> {
    let base = image::open(path).ok()?.into_rgba8();
    if base.dimensions() != PHOTO { return None; }
    save_photo(render(base, edits)?, to)
}

#[test]
fn edits_are_reversible_and_new_strokes_replace_redo() {
    let mut scene = Scene::default();
    let base = RgbaImage::from_pixel(90, 160, Rgba([0, 0, 0, 255]));
    scene.push(Edit::Pen(vec![[0.1, 0.5], [0.9, 0.5]], [255, 0, 0, 255], 0.05));
    let painted = render(base.clone(), &scene.edits).unwrap();
    assert_eq!(painted.get_pixel(45, 80)[0], 255);
    scene.undo(false);
    assert_eq!(render(base.clone(), &scene.edits), Some(base.clone()));
    scene.undo(true);
    assert_eq!(render(base.clone(), &scene.edits), Some(painted));
    scene.undo(false);
    scene.push(Edit::Rotate);
    scene.push(Edit::Crop([0.75, 0.8], [0.25, 0.2]));
    assert!(scene.redo.is_empty());
    scene.push(Edit::Stamp([0.5, 0.5], Arc::new(RgbaImage::from_pixel(3, 3, Rgba([0, 255, 0, 255]))), 0.2));
    let result = render(base, &scene.edits).unwrap();
    assert_eq!(result.dimensions(), (90, 160));
    assert_eq!(result.get_pixel(45, 80)[1], 255);
    let mask = label("Привет", [255; 4], 36, 500).unwrap();
    assert!(mask.pixels().any(|pixel| pixel[3] > 0));
}

#[test]
fn full_turn_keeps_pixels_and_export_creates_a_separate_story() {
    let source = RgbaImage::from_fn(27, 48, |x, y| Rgba([x as u8, y as u8, 10, 255]));
    let turns = vec![Arc::new(Edit::Rotate); 4];
    assert_eq!(render(source.clone(), &turns), Some(source));
    let folder = tempfile::tempdir().unwrap();
    let input = folder.path().join("input.jpg");
    let output = folder.path().join("output.jpg");
    let base = RgbaImage::from_pixel(PHOTO.0, PHOTO.1, Rgba([0, 0, 0, 255]));
    save_photo(base, &input).unwrap();
    let initial = std::fs::read(&input).unwrap();
    let edits = [Arc::new(Edit::Pen(vec![[0.5, 0.5]], [255; 4], 0.05))];
    let ready = finish(&input, &edits, &output).unwrap();
    assert_eq!(std::fs::read(&input).unwrap(), initial);
    assert_eq!(ready.preview.buffer().dimensions(), (270, 480));
    let result = image::open(output).unwrap().into_rgb8();
    assert_eq!(result.dimensions(), PHOTO);
    assert!(result.get_pixel(540, 960)[0] > 240);
}
