//! Places of photos and videos that were sent together, by `ui/grouped_layout.cpp`.

/// A place in the grid, `sides` are the edges it touches: left, top, right, bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Tile {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub sides: [bool; 4],
}

impl Tile {
    /// Corners from the top left one stay round only at the corners of the grid.
    pub fn corners(&self, [a, b, c, d]: [f32; 4]) -> [f32; 4] {
        let [left, top, right, bottom] = self.sides;
        let keep = |on: bool, radius: f32| if on { radius } else { 0. };
        [keep(left && top, a), keep(right && top, b), keep(right && bottom, c), keep(left && bottom, d)]
    }
}

fn tile(x: f32, y: f32, width: f32, height: f32, sides: &str) -> Tile {
    Tile { x, y, width, height, sides: ['l', 't', 'r', 'b'].map(|side| sides.contains(side)) }
}

/// The grid for pictures with these proportions and its height.
pub(super) fn layout(ratios: &[f32], width: f32, least: f32, space: f32) -> (Vec<Tile>, f32) {
    let count = ratios.len();
    let average = (1. + ratios.iter().sum::<f32>()) / count.max(1) as f32;
    let tiles = if count >= 5 || (count > 1 && ratios.iter().any(|ratio| *ratio > 2.)) {
        rows(ratios, average, width, least, space)
    } else {
        few(ratios, average, width, least, space)
    };
    let height = tiles.iter().map(|tile| tile.y + tile.height).fold(0., f32::max);
    (tiles, height)
}

fn few(ratios: &[f32], average: f32, width: f32, least: f32, space: f32) -> Vec<Tile> {
    let height = width;
    let kind = |i: usize| match ratios[i] {
        ratio if ratio > 1.2 => 'w',
        ratio if ratio < 0.8 => 'n',
        _ => 'q',
    };
    match *ratios {
        [] => Vec::new(),
        [one] => vec![tile(0., 0., width, (width / one).floor(), "ltrb")],
        [a, b] if kind(0) == 'w' && kind(1) == 'w' && average > 1.4 && b - a < 0.2 => {
            let h = (width / a).min(width / b).min((height - space) / 2.).round();
            vec![tile(0., 0., width, h, "ltr"), tile(0., h + space, width, h, "lbr")]
        }
        [a, b] if kind(0) == kind(1) && kind(0) != 'n' => {
            let w = ((width - space) / 2.).floor();
            let h = (w / a).min(w / b).min(height).round();
            vec![tile(0., 0., w, h, "tlb"), tile(w + space, 0., w, h, "trb")]
        }
        [a, b] => {
            let own = (width - space) / a / (1. / a + 1. / b);
            let second = own.max(0.4 * (width - space)).round().min(width - space - (least * 1.5).round());
            let first = width - second - space;
            let h = (first / a).min(second / b).round().min(height);
            vec![tile(0., 0., first, h, "tlb"), tile(first + space, 0., second, h, "trb")]
        }
        [a, b, c] if kind(0) == 'n' => {
            let third = ((height - space) / 2.).min(b * (width - space) / (c + b)).round();
            let second = height - third - space;
            let right = ((width - space) / 2.).min((third * c).min(second * b)).round().max(least);
            let left = (height * a).round().min(width - space - right);
            vec![
                tile(0., 0., left, height, "tlb"),
                tile(left + space, 0., right, second, "tr"),
                tile(left + space, second + space, right, third, "br"),
            ]
        }
        [a, b, c] => {
            let first = (width / a).min((height - space) * 0.66).round();
            let w = ((width - space) / 2.).floor();
            let h = (w / b).min(w / c).round().min(height - first - space);
            vec![
                tile(0., 0., width, first, "ltr"),
                tile(0., first + space, w, h, "bl"),
                tile(w + space, first + space, width - w - space, h, "br"),
            ]
        }
        [a, b, c, d, ..] if kind(0) == 'w' => {
            let first = (width / a).min((height - space) * 0.66).round();
            let full = width - 2. * space;
            let h = (full / (b + c + d)).round();
            let w0 = (full * 0.4).min(h * b).round().max(least);
            let w2 = least.max(full * 0.33).max(h * d).round();
            let w1 = width - w0 - w2 - 2. * space;
            let h = h.min(height - first - space);
            let y = first + space;
            vec![
                tile(0., 0., width, first, "ltr"),
                tile(0., y, w0, h, "bl"),
                tile(w0 + space, y, w1, h, "b"),
                tile(w0 + space + w1 + space, y, w2, h, "rb"),
            ]
        }
        [a, b, c, d, ..] => {
            let w0 = (height * a).min((width - space) * 0.6).round();
            let w = ((height - 2. * space) / (1. / b + 1. / c + 1. / d)).round();
            let (h0, h1) = ((w / b).round(), (w / c).round());
            let h2 = height - h0 - h1 - 2. * space;
            let w1 = (width - w0 - space).min(w).max(least);
            vec![
                tile(0., 0., w0, height, "tlb"),
                tile(w0 + space, 0., w1, h0, "tr"),
                tile(w0 + space, h0 + space, w1, h1, "r"),
                tile(w0 + space, h0 + h1 + 2. * space, w1, h2, "br"),
            ]
        }
    }
}

/// Lines of up to four pictures, their number is chosen by the height.
fn rows(ratios: &[f32], average: f32, width: f32, least: f32, space: f32) -> Vec<Tile> {
    let count = ratios.len();
    let ratios: Vec<f32> = ratios
        .iter()
        .map(|ratio| if average > 1.1 { ratio.clamp(1., 2.75) } else { ratio.clamp(0.6667, 1.) })
        .collect();
    let wanted = (width * 4. / 3.).floor();
    let mut attempts: Vec<Vec<usize>> = Vec::new();
    for first in 1..count {
        attempts.push(vec![first, count - first]);
    }
    attempts.retain(|lines| lines.iter().all(|line| *line <= 3));
    let middle = if average < 0.85 { 4 } else { 3 };
    for first in 1..=3 {
        for second in 1..=middle {
            if first + second < count && count - first - second <= 3 {
                attempts.push(vec![first, second, count - first - second]);
            }
        }
    }
    for first in 1..=3 {
        for second in 1..=3 {
            for third in 1..=3 {
                if first + second + third < count && count - first - second - third <= 3 {
                    attempts.push(vec![first, second, third, count - first - second - third]);
                }
            }
        }
    }
    let heights = |lines: &[usize]| -> Vec<f32> {
        let mut from = 0;
        lines
            .iter()
            .map(|line| {
                let sum: f32 = ratios[from..from + line].iter().sum();
                from += line;
                (width - (*line as f32 - 1.) * space) / sum
            })
            .collect()
    };
    let badness = |lines: &[usize]| {
        let heights = heights(lines);
        let total = heights.iter().sum::<f32>() + space * (lines.len() as f32 - 1.);
        let low = heights.iter().copied().fold(f32::MAX, f32::min) < least;
        let narrowing = lines.windows(2).any(|pair| pair[0] > pair[1]);
        (total - wanted).abs() * if low { 1.5 } else { 1. } * if narrowing { 1.5 } else { 1. }
    };
    let mut best: Option<(f32, &Vec<usize>)> = None;
    for lines in &attempts {
        let own = badness(lines);
        if best.is_none_or(|(known, _)| own < known) {
            best = Some((own, lines));
        }
    }
    let Some((_, lines)) = best else {
        return Vec::new();
    };
    let mut result = Vec::with_capacity(count);
    let mut y = 0.;
    for (row, (line, line_height)) in lines.iter().zip(heights(lines)).enumerate() {
        let height = line_height.round();
        let mut x = 0.;
        for column in 0..*line {
            let last = column + 1 == *line;
            let own = if last { width - x } else { (ratios[result.len()] * line_height).round() };
            result.push(Tile {
                x,
                y,
                width: own,
                height,
                sides: [column == 0, row == 0, last, row + 1 == lines.len()],
            });
            x += own + space;
        }
        y += height + space;
    }
    result
}

/// Checked together with the window.
pub(super) fn check() {
    let sample = [1.5, 0.7, 1., 1.78, 0.56, 1.33, 2.4, 0.9, 1.2, 1.6];
    for count in 1..=10 {
        for shift in 0..10 {
            let ratios: Vec<f32> = (0..count).map(|i| sample[(i * 3 + shift) % 10]).collect();
            let (tiles, height) = layout(&ratios, 430., 100., 4.);
            assert_eq!(tiles.len(), count, "{ratios:?}");
            for (i, a) in tiles.iter().enumerate() {
                assert!(a.width > 0. && a.height > 0. && a.x + a.width <= 430.5 && a.y + a.height <= height, "{ratios:?} {a:?}");
                for b in &tiles[i + 1..] {
                    let apart = a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y;
                    assert!(apart, "{ratios:?} {a:?} {b:?}");
                }
            }
            for corner in 0..4 {
                let round = tiles.iter().filter(|tile| tile.corners([1.; 4])[corner] > 0.).count();
                assert_eq!(round, 1, "{ratios:?}");
            }
        }
    }
    // The same as in the original.
    let (two, height) = layout(&[1.5, 1.5], 430., 100., 4.);
    assert_eq!((two[0].width, two[1].y, height), (430., 217., 430.));
    let (three, _) = layout(&[1.5, 1., 1.], 430., 100., 4.);
    assert_eq!((three[0].height, three[1].width, three[1].height), (281., 213., 145.));
}
