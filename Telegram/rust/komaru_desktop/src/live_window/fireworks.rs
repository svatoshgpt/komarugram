//! By `fireworks_animation.cpp`.

const PARTICLES_COUNT: usize = 60;
const FALL_COUNT: usize = 30;
const FIRST_UPDATE_TIME: u64 = 16;
const FIREWORK_WIDTH: f64 = 480.0;
const FIREWORK_HEIGHT: f64 = 320.0;
const SMALL_SIDE: u8 = 2;
const RANDOM_PER_PARTICLE: usize = 10;

const COLORS: [u32; 6] = [
    0xE8BC2C,
    0xD0049E,
    0x02CBFE,
    0x5723FD,
    0xFE8C27,
    0x6CB859,
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Shape {
    Circle {
        radius: f32,
    },
    Rectangle {
        width: f32,
        height: f32,
        radius: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Piece {
    pub x: f32,
    pub y: f32,
    pub shape: Shape,
    pub angle: f32,
    pub color: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParticleType {
    Circle,
    Rectangle,
}

#[derive(Clone, Copy)]
struct Particle {
    x: f64,
    y: f64,
    move_x: f64,
    move_y: f64,
    rotation: u16,
    kind: ParticleType,
    color: u8,
    right: bool,
    size: u8,
    x_finished: u8,
    finished_start: u8,
    finished: bool,
}

struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 {
                0x9E37_79B9_7F4A_7C15
            } else {
                seed
            },
        }
    }

    fn next_u32(&mut self) -> u32 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32) as u32
    }
}

pub(super) struct Fireworks {
    particles: Vec<Particle>,
    rng: Rng,
    last_update: u64,
    speed_coef: f64,
    falling_down: i32,
    started_fall: bool,
    animating: bool,
    width: f64,
    height: f64,
}

impl Fireworks {
    /// `seed` makes the same result every time, use a small own generator (xorshift64*), never 0 inside.
    pub(super) fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let mut particles = Vec::with_capacity(PARTICLES_COUNT + FALL_COUNT);
        for _ in 0..PARTICLES_COUNT {
            particles.push(Self::init_particle(&mut rng, false));
        }
        Self {
            particles,
            rng,
            last_update: 0,
            speed_coef: 1.0,
            falling_down: 0,
            started_fall: false,
            animating: true,
            width: 0.0,
            height: 0.0,
        }
    }

    /// Moves to the time `now` in milliseconds (never goes back) in a place of this size in pixels. Returns `false` when there is nothing to draw any more.
    pub(super) fn step(&mut self, now: u64, width: f32, height: f32) -> bool {
        if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
            self.width = 0.0;
            self.height = 0.0;
            return false;
        }
        self.width = width as f64;
        self.height = height as f64;
        if !self.animating {
            return false;
        }

        let passed = if self.last_update != 0 {
            now.saturating_sub(self.last_update)
        } else {
            FIRST_UPDATE_TIME
        };
        self.last_update = now.max(self.last_update);

        let speed_coef = self.speed_coef;
        let mut falling_down = self.falling_down;
        let mut all_finished = true;
        for particle in &mut self.particles {
            Self::update_particle(particle, passed, speed_coef, &mut falling_down);
            if !particle.finished {
                all_finished = false;
            }
        }
        self.falling_down = falling_down;

        if all_finished {
            self.animating = false;
        } else if self.falling_down >= (PARTICLES_COUNT as i32) / 2 && self.speed_coef > 0.2 {
            self.start_fall();
            self.speed_coef -= passed as f64 / 16.0 * 0.15;
            if self.speed_coef < 0.2 {
                self.speed_coef = 0.2;
            }
        }

        self.animating
    }

    /// What to draw after the last `step`, in the order of the original.
    pub(super) fn pieces(&self) -> impl Iterator<Item = Piece> + '_ {
        let active = self.animating && self.width > 0.0 && self.height > 0.0;
        let width = self.width;
        let height = self.height;
        self.particles
            .iter()
            .filter(move |p| active && !p.finished)
            .map(move |p| Self::to_piece(p, width, height))
    }

    fn start_fall(&mut self) {
        if self.started_fall {
            return;
        }
        self.started_fall = true;
        for _ in 0..FALL_COUNT {
            self.particles.push(Self::init_particle(&mut self.rng, true));
        }
    }

    fn init_particle(rng: &mut Rng, falling: bool) -> Particle {
        let mut random = [0u32; RANDOM_PER_PARTICLE];
        for slot in &mut random {
            *slot = rng.next_u32();
        }
        let mut index = 0usize;
        let mut next_u32 = || -> u32 {
            let value = random[index];
            index += 1;
            value
        };

        let color = (next_u32() % COLORS.len() as u32) as u8;
        let kind = if next_u32() % 2 != 0 {
            ParticleType::Rectangle
        } else {
            ParticleType::Circle
        };
        let right = (next_u32() % 2) == 1;
        let finished_start = (1 + next_u32() % 2) as u8;

        let (size, rotation) = match kind {
            ParticleType::Circle => {
                let f = next_u32() as f64 / u32::MAX as f64;
                ((6.0 + f * 3.0) as u8, 0)
            }
            ParticleType::Rectangle => {
                let f = next_u32() as f64 / u32::MAX as f64;
                let rot = (next_u32() % 360) as u16;
                ((6.0 + f * 6.0) as u8, rot)
            }
        };

        let (x, y, move_x, move_y, x_finished) = if falling {
            let fy = next_u32() as f64 / u32::MAX as f64;
            let y = -fy * FIREWORK_HEIGHT * (1.2_f32 as f64);
            let x = (5 + next_u32() % (FIREWORK_WIDTH as u32 - 10)) as f64;
            (x, y, 0.0, 0.0, finished_start)
        } else {
            let x_offset = (4 + next_u32() % 10) as f64;
            let y_offset = (FIREWORK_HEIGHT as u32) / 4;
            let x = if right {
                FIREWORK_WIDTH + x_offset
            } else {
                -x_offset
            };
            let fx = next_u32() as f64 / u32::MAX as f64;
            let move_x = if right { -1.0 } else { 1.0 } * (1.2 + fx * 4.0);
            let fy = next_u32() as f64 / u32::MAX as f64;
            let move_y = -(4.0 + fy * 4.0);
            let y = (y_offset / 2 + next_u32() % (y_offset * 2)) as f64;
            (x, y, move_x, move_y, 0)
        };

        Particle {
            x,
            y,
            move_x,
            move_y,
            rotation,
            kind,
            color,
            right,
            size,
            x_finished,
            finished_start,
            finished: false,
        }
    }

    fn update_particle(particle: &mut Particle, dt: u64, speed_coef: f64, falling_down: &mut i32) {
        if particle.finished {
            return;
        }
        let move_coef = dt as f64 / 16.0;
        particle.x += particle.move_x * move_coef;
        particle.y += particle.move_y * move_coef;

        if particle.x_finished != 0 {
            const DP: f64 = 0.5;
            if particle.x_finished == 1 {
                particle.move_x += DP * move_coef * 0.05;
                if particle.move_x >= DP {
                    particle.x_finished = 2;
                }
            } else {
                particle.move_x -= DP * move_coef * (0.05_f32 as f64);
                if particle.move_x <= -DP {
                    particle.x_finished = 1;
                }
            }
        } else if particle.right {
            if particle.move_x < 0.0 {
                particle.move_x += move_coef * (0.05_f32 as f64);
                if particle.move_x >= 0.0 {
                    particle.move_x = 0.0;
                    particle.x_finished = particle.finished_start;
                }
            }
        } else if particle.move_x > 0.0 {
            particle.move_x -= move_coef * (0.05_f32 as f64);
            if particle.move_x <= 0.0 {
                particle.move_x = 0.0;
                particle.x_finished = particle.finished_start;
            }
        }

        const Y_EDGE: f64 = -0.5;
        let was_negative = particle.move_y < Y_EDGE;
        if particle.move_y > Y_EDGE {
            particle.move_y += (1.0 / 3.0) * move_coef * speed_coef;
        } else {
            particle.move_y += (1.0 / 3.0) * move_coef;
        }
        if was_negative && particle.move_y > Y_EDGE {
            *falling_down += 1;
        }

        if particle.kind == ParticleType::Rectangle {
            let added = particle.rotation as f64 + move_coef * 10.0;
            let mut rot = if added.is_finite() && added >= 0.0 {
                if added > 720.0 {
                    added % 360.0
                } else {
                    added
                }
            } else {
                0.0
            } as u16;
            if rot > 360 {
                rot -= 360;
            }
            particle.rotation = rot;
        }

        if particle.y >= FIREWORK_HEIGHT {
            particle.finished = true;
        }
    }

    fn to_piece(particle: &Particle, width: f64, height: f64) -> Piece {
        let x = particle.x * width / FIREWORK_WIDTH;
        let y = particle.y * height / FIREWORK_HEIGHT;
        let color = COLORS[particle.color as usize];

        match particle.kind {
            ParticleType::Circle => {
                // QPainter::drawEllipse(x, y, size, size) uses top-left (x, y).
                let radius = particle.size as f64 * 0.5;
                Piece {
                    x: (x + radius) as f32,
                    y: (y + radius) as f32,
                    shape: Shape::Circle {
                        radius: radius as f32,
                    },
                    angle: 0.0,
                    color,
                }
            }
            ParticleType::Rectangle => {
                // QRect(-size, -_smallSide, size, _smallSide) is rotated around its bottom-right corner at (x, y).
                let w = particle.size as f64;
                let h = SMALL_SIDE as f64;
                let angle = particle.rotation as f64;
                let (sin, cos) = angle.to_radians().sin_cos();
                let lx = -w * 0.5;
                let ly = -h * 0.5;
                let cx = x + (lx * cos - ly * sin);
                let cy = y + (lx * sin + ly * cos);
                Piece {
                    x: cx as f32,
                    y: cy as f32,
                    shape: Shape::Rectangle {
                        width: w as f32,
                        height: h as f32,
                        radius: h as f32,
                    },
                    angle: angle as f32,
                    color,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_piece_valid(piece: &Piece) {
        assert!(piece.x.is_finite());
        assert!(piece.y.is_finite());
        assert!(piece.angle.is_finite());
        assert!(COLORS.contains(&piece.color));
        match piece.shape {
            Shape::Circle { radius } => {
                assert!(radius.is_finite() && radius > 0.0);
            }
            Shape::Rectangle {
                width,
                height,
                radius,
            } => {
                assert!(width.is_finite() && width > 0.0);
                assert!(height.is_finite() && height > 0.0);
                assert!(radius.is_finite() && radius >= 0.0);
            }
        }
    }

    #[test]
    fn same_seed_gives_same_pieces() {
        let mut a = Fireworks::new(42);
        let mut b = Fireworks::new(42);
        let mut c = Fireworks::new(0);
        let mut d = Fireworks::new(0);

        for t in [16, 32, 160, 320, 640] {
            let alive_a = a.step(t, 480.0, 320.0);
            let alive_b = b.step(t, 480.0, 320.0);
            assert_eq!(alive_a, alive_b);
            let pa: Vec<_> = a.pieces().collect();
            let pb: Vec<_> = b.pieces().collect();
            assert!(!pa.is_empty());
            assert_eq!(pa, pb);

            assert_eq!(c.step(t, 480.0, 320.0), d.step(t, 480.0, 320.0));
            let pc: Vec<_> = c.pieces().collect();
            let pd: Vec<_> = d.pieces().collect();
            assert!(!pc.is_empty());
            assert_eq!(pc, pd);
        }

        let mut e = Fireworks::new(1);
        e.step(16, 480.0, 320.0);
        let mut f = Fireworks::new(0);
        f.step(16, 480.0, 320.0);
        assert_ne!(e.pieces().collect::<Vec<_>>(), f.pieces().collect::<Vec<_>>());
    }

    #[test]
    fn ends_within_sane_time() {
        let mut fw = Fireworks::new(123);
        let mut finished = false;
        for frame in 1..=625u64 {
            let alive = fw.step(frame * 16, 480.0, 320.0);
            if frame == 1 {
                assert!(alive);
                assert_eq!(fw.pieces().count(), PARTICLES_COUNT);
            }
            if !alive {
                finished = true;
                break;
            }
        }
        assert!(finished);
        assert_eq!(fw.pieces().count(), 0);
        assert!(!fw.step(20_000, 480.0, 320.0));
        assert_eq!(fw.pieces().count(), 0);
    }

    #[test]
    fn pieces_never_have_nan() {
        let mut fw = Fireworks::new(7);
        let mut alive = true;
        for frame in 1..=1000u64 {
            alive = fw.step(frame * 16, 480.0, 320.0);
            for piece in fw.pieces() {
                assert_piece_valid(&piece);
            }
            if !alive {
                break;
            }
        }
        assert!(!alive);
    }

    #[test]
    fn zero_size() {
        let mut fw = Fireworks::new(99);
        for (i, (w, h)) in [
            (0.0, 0.0),
            (480.0, 0.0),
            (0.0, 320.0),
            (-10.0, 320.0),
            (f32::NAN, 320.0),
            (480.0, f32::INFINITY),
        ]
        .into_iter()
        .enumerate()
        {
            assert!(!fw.step((i as u64 + 1) * 16, w, h));
            assert_eq!(fw.pieces().count(), 0);
        }

        assert!(fw.step(200, 480.0, 320.0));
        assert_eq!(fw.pieces().count(), PARTICLES_COUNT);
        for piece in fw.pieces() {
            assert_piece_valid(&piece);
        }
    }

    #[test]
    fn one_pause_of_an_hour() {
        let mut fw = Fireworks::new(55);
        assert!(fw.step(100, 480.0, 320.0));
        for piece in fw.pieces() {
            assert_piece_valid(&piece);
        }

        let mut now = 100 + 3_600_000;
        let mut alive = fw.step(now, 480.0, 320.0);
        for piece in fw.pieces() {
            assert_piece_valid(&piece);
        }

        for _ in 0..1000 {
            if !alive {
                break;
            }
            now += 16;
            alive = fw.step(now, 480.0, 320.0);
            for piece in fw.pieces() {
                assert_piece_valid(&piece);
            }
        }
        assert!(!alive);
        assert_eq!(fw.pieces().count(), 0);
    }
}
