use super::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

const LIMIT: usize = 60;
const TICK: Duration = Duration::from_nanos(1_000_000_000 / 30);

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
struct Tile {
    file: i64,
    side: u32,
    tint: Option<[u8; 3]>,
}

type Frames = HashMap<Tile, Arc<RenderImage>>;

#[derive(Default, PartialEq, Clone)]
struct Request {
    paths: HashMap<i64, PathBuf>,
    tiles: Vec<Tile>,
    still: bool,
    /// Some of the frames can be gone after every change.
    serial: u64,
}

#[derive(Default)]
struct Screen {
    visible: Vec<Tile>,
    files: Vec<i64>,
    request: Request,
    frames: Frames,
    running: bool,
}

impl Drop for Screen {
    fn drop(&mut self) {
        for (_, frame) in self.frames.drain() {
            widgets::bury(frame);
        }
    }
}

thread_local! {
    static CURRENT: RefCell<std::rc::Weak<RefCell<Screen>>> = Default::default();
}

pub(super) fn frame(file: i64, side: u32, tint: Option<gpui::Hsla>) -> Option<Arc<RenderImage>> {
    let motion = Motion(CURRENT.with_borrow(|weak| weak.upgrade())?);
    motion.frame(file, side, tint)
}

pub(super) fn selected(file: i64) -> bool {
    CURRENT.with_borrow(|weak| weak.upgrade().is_some_and(|s| s.borrow().files.contains(&file)))
}

pub(in crate::live_window) fn first(path: &std::path::Path, side: u32) -> Option<image::Frame> {
    let mut player = open(path, Instant::now())?;
    Some(image::Frame::new(player.animation.draw(0, side)?))
}

#[cfg(debug_assertions)]
pub(super) fn visible_files() -> usize {
    CURRENT.with_borrow(|weak| weak.upgrade().map_or(0, |screen| screen.borrow().files.len()))
}

#[derive(Default)]
pub(in crate::live_window) struct Motion(Rc<RefCell<Screen>>);

impl Motion {
    pub(in crate::live_window) fn begin(&self) {
        CURRENT.replace(Rc::downgrade(&self.0));
        let mut screen = self.0.borrow_mut();
        screen.visible.clear();
        screen.files.clear();
    }

    fn frame(&self, file: i64, side: u32, tint: Option<gpui::Hsla>) -> Option<Arc<RenderImage>> {
        let mut screen = self.0.borrow_mut();
        if !screen.files.contains(&file) {
            if screen.files.len() >= LIMIT {
                return None;
            }
            screen.files.push(file);
        }
        let tint = tint.map(gpui::Rgba::from).map(|c| [c.b, c.g, c.r].map(|x| (x * 255.).round() as u8));
        let tile = Tile { file, side: side.min(1024), tint };
        if !screen.visible.contains(&tile) {
            screen.visible.push(tile);
        }
        screen.frames.get(&tile).cloned()
    }

    pub(in crate::live_window) fn files(&self) -> Vec<i64> {
        self.0.borrow().files.clone()
    }

    pub(in crate::live_window) fn sync(&self, session: &Session, still: bool, cx: &mut Context<LiveWindow>) {
        let mut screen = self.0.borrow_mut();
        let paths = screen.files.iter().filter_map(|&id| {
            Some((id, session.attachments.previews.get(&id)?.as_ref()?.clone()))
        }).collect();
        let mut next = Request { paths, tiles: screen.visible.clone(), still, serial: screen.request.serial };
        if next == screen.request {
            return;
        }
        next.serial += 1;
        let reset = next.still != screen.request.still;
        screen.frames.retain(|tile, image| {
            let keep = !reset && next.tiles.contains(tile) && next.paths.contains_key(&tile.file);
            if !keep {
                widgets::bury(image.clone());
            }
            keep
        });
        screen.request = next;
        if screen.running || screen.request.paths.is_empty() {
            return;
        }
        screen.running = true;
        let weak = Rc::downgrade(&self.0);
        cx.spawn(async move |view, cx| {
            let mut players = HashMap::new();
            loop {
                let Some(state) = weak.upgrade() else { return };
                let request = state.borrow().request.clone();
                if request.paths.is_empty() {
                    state.borrow_mut().running = false;
                    return;
                }
                let started = Instant::now();
                let (updated, drawn, mut more, request) = cx.background_executor().spawn(async move {
                    let (drawn, more) = draw(&mut players, &request, started);
                    (players, drawn, more, request)
                }).await;
                players = updated;
                let mut changed = false;
                {
                    let mut screen = state.borrow_mut();
                    let same = screen.request == request;
                    if !same {
                        players.values_mut().flatten().for_each(|player| player.last = None);
                        more = true;
                    }
                    for (tile, image) in drawn {
                        // Others were scrolled away while it was drawn.
                        let wanted = same || screen.request.still == request.still && screen.request.tiles.contains(&tile);
                        if !wanted {
                            continue;
                        }
                        if let Some(old) = screen.frames.insert(tile, image) {
                            widgets::bury(old);
                        }
                        changed = true;
                    }
                    if !more {
                        screen.running = false;
                    }
                }
                if changed && view.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
                if !more {
                    return;
                }
                drop(state);
                cx.background_executor().timer(TICK.saturating_sub(started.elapsed())).await;
            }
        }).detach();
    }
}

/// Emoji that are videos are not larger.
const VIDEO: u32 = 100;

enum Picture {
    Lines(komaru_lottie::Animation),
    Video(PathBuf, u32, komaru_desktop::playback::Clip),
}

impl Picture {
    fn frames(&self) -> usize {
        match self {
            Self::Lines(own) => own.frames,
            Self::Video(_, _, clip) => clip.frames.len(),
        }
    }

    fn rate(&self) -> f64 {
        match self {
            Self::Lines(own) => own.rate,
            Self::Video(_, _, clip) => clip.rate,
        }
    }

    fn draw(&mut self, frame: usize, side: u32) -> Option<image::RgbaImage> {
        match self {
            Self::Lines(own) => {
                let (width, height, bytes) = own.draw(frame, side);
                image::RgbaImage::from_raw(width, height, bytes)
            }
            Self::Video(path, old, clip) => {
                if *old < side.min(VIDEO) {
                    *clip = komaru_desktop::playback::clip(path, side.min(VIDEO))?;
                    *old = side.min(VIDEO);
                }
                clip.frames.get(frame).or(clip.frames.last()).cloned()
            }
        }
    }
}

struct Player {
    animation: Picture,
    start: Instant,
    last: Option<(usize, Vec<Tile>)>,
    slow: bool,
}

fn open(path: &std::path::Path, start: Instant) -> Option<Player> {
    use std::io::Read;
    let mut bytes = vec![];
    std::fs::File::open(path).ok()?.take((2 << 20) + 1).read_to_end(&mut bytes).ok()?;
    let animation = if bytes.starts_with(&[0x1f, 0x8b]) {
        Picture::Lines(komaru_lottie::Animation::open(&bytes)?)
    } else {
        Picture::Video(path.into(), 32, komaru_desktop::playback::clip(path, 32)?)
    };
    Some(Player { animation, start, last: None, slow: false })
}

fn draw(players: &mut HashMap<i64, Option<Player>>, request: &Request, now: Instant) -> (Frames, bool) {
    players.retain(|id, _| request.paths.contains_key(id));
    let mut frames = Frames::new();
    let mut more = false;
    for (&id, path) in &request.paths {
        let Some(player) = players.entry(id).or_insert_with(|| open(path, now)) else { continue };
        let tiles: Vec<_> = request.tiles.iter().copied().filter(|t| t.file == id).collect();
        let Some(side) = tiles.iter().map(|t| t.side).max() else { continue };
        let animation = &mut player.animation;
        let moving = !request.still && animation.frames() > 1 && !player.slow;
        let frame = if moving {
            (now.duration_since(player.start).as_secs_f64() * animation.rate()) as usize % animation.frames()
        } else {
            0
        };
        if !request.still && player.last.as_ref().is_some_and(|(n, sizes)| *n == frame && *sizes == tiles) {
            more |= moving;
            continue;
        }
        let started = Instant::now();
        let base = animation.draw(frame, side);
        player.slow |= started.elapsed() > Duration::from_millis(400);
        more |= moving && !player.slow;
        let Some(base) = base else { continue };
        let most = base.width().max(base.height());
        for &tile in &tiles {
            let fitted = |own: u32| (own * tile.side / most).max(1);
            let (width, height) = (fitted(base.width()), fitted(base.height()));
            let mut image = komaru_desktop::playback::resize_transparent(base.clone(), width, height);
            if let Some(bgr) = tile.tint {
                for pixel in image.pixels_mut() {
                    pixel.0[..3].copy_from_slice(&bgr);
                }
            }
            frames.insert(tile, Arc::new(RenderImage::new([image::Frame::new(image)])));
        }
        player.last = Some((frame, tiles));
    }
    (frames, more)
}

pub(super) fn check() {
    let motion = Motion::default();
    motion.begin();
    for file in 1..=100 {
        motion.frame(file, 24, None);
        motion.frame(file, 24, None);
    }
    assert_eq!(motion.files().len(), LIMIT);
    assert_eq!(motion.0.borrow().visible.len(), LIMIT);
    assert!(selected(LIMIT as i64));
    assert!(!selected(LIMIT as i64 + 1));
    motion.frame(1, 48, Some(gpui::rgb(0x123456).into()));
    assert_eq!(motion.0.borrow().visible.len(), LIMIT + 1);
    motion.begin();
    assert!(motion.files().is_empty());
    let Some(folder) = std::env::var_os("KOMARU_TEST_CIRCLES") else { return };
    let path = PathBuf::from(folder).join("00.tgs");
    if !path.is_file() {
        return;
    }
    let tile = Tile { file: 1, side: 32, tint: Some([10, 70, 190]) };
    let mut request = Request { paths: HashMap::from([(1, path)]), tiles: vec![tile, Tile { side: 64, ..tile }], still: false, serial: 0 };
    let mut players = HashMap::new();
    let now = Instant::now();
    let (first, _) = draw(&mut players, &request, now);
    assert_eq!((players.len(), first.len()), (1, 2));
    let poster = self::first(&request.paths[&1], tile.side).unwrap();
    assert_eq!(poster.buffer().dimensions(), (tile.side, tile.side));
    let (second, _) = draw(&mut players, &request, now + Duration::from_millis(500));
    assert_ne!(first[&tile].as_bytes(0), second[&tile].as_bytes(0));
    assert!(second[&tile].as_bytes(0).unwrap().chunks_exact(4).all(|p| p[..3] == [10, 70, 190]));
    request.still = true;
    let (stopped, more) = draw(&mut players, &request, now + Duration::from_millis(600));
    assert!(!more);
    assert_eq!(stopped[&tile].as_bytes(0), first[&tile].as_bytes(0));
    draw(&mut players, &Request::default(), now);
    assert!(players.is_empty());
}
