//! Something like a game: a camera that looks around, things that fly by, and
//! a line of letters that stays. It never repeats, and like in the real world
//! small spots are less bright than large ones, because codecs count on that.

pub struct Film {
    width: usize,
    height: usize,
    /// A larger picture that the camera looks at.
    world: Vec<[u8; 4]>,
    world_width: usize,
}

const AROUND: usize = 512;
const THINGS: usize = 12;
const THING: (usize, usize) = (160, 120);

impl Film {
    pub fn new(width: u32, height: u32) -> Film {
        let (width, height) = (width as usize, height as usize);
        let world_width = width + AROUND;
        let mut light = vec![0.0f32; world_width * (height + AROUND)];
        for step in [256, 128, 64, 32, 16, 8, 4, 2] {
            let strength = step as f32 / 256.0 * 90.0 + 2.0;
            let spot = |x: usize, y: usize| {
                let mut dice = (x * 7919 + y * 104_729 + step) as u32;
                for _ in 0..3 {
                    dice = (dice ^ dice >> 15).wrapping_mul(0x2C1B_3C6D);
                }
                (dice >> 24) as f32 / 255.0 - 0.5
            };
            for (n, light) in light.iter_mut().enumerate() {
                let (x, y) = (n % world_width, n / world_width);
                let (left, right) = ((x % step) as f32 / step as f32, (x / step, y / step));
                let down = (y % step) as f32 / step as f32;
                let (x, y) = right;
                let upper = spot(x, y) * (1.0 - left) + spot(x + 1, y) * left;
                let lower = spot(x, y + 1) * (1.0 - left) + spot(x + 1, y + 1) * left;
                *light += (upper * (1.0 - down) + lower * down) * strength;
            }
        }
        let world = light.iter().enumerate().map(|(n, light)| {
            let colour = (n % world_width) as f32 / world_width as f32 * 60.0;
            [
                light + 100.0 + colour,
                light + 120.0,
                light + 160.0 - colour,
                255.0,
            ]
            .map(|byte| byte.clamp(0.0, 255.0) as u8)
        });
        Film {
            width,
            height,
            world: world.collect(),
            world_width,
        }
    }

    pub fn picture(&self, number: u32) -> Vec<u8> {
        let time = number as f32;
        let way = |speed: f32, room: usize| {
            ((time * speed).sin() * 0.5 + 0.5) * (room.saturating_sub(1)) as f32
        };
        let (x, y) = (way(0.021, AROUND) as usize, way(0.013, AROUND) as usize);
        let mut picture = Vec::with_capacity(self.width * self.height);
        for row in y..y + self.height {
            picture.extend_from_slice(&self.world[row * self.world_width + x..][..self.width]);
        }
        for thing in 0..THINGS {
            let speed = 0.02 + thing as f32 * 0.003;
            let x = way(speed, self.width - THING.0) as usize;
            let y = way(speed * 0.77, self.height - THING.1) as usize;
            for row in 0..THING.1 {
                let from = &self.world[(thing * 100 % 300 + row) * self.world_width..][..THING.0];
                let to = &mut picture[(y + row) * self.width + x..][..THING.0];
                for (to, from) in to.iter_mut().zip(from) {
                    *to = from.map(|byte| 255 - byte);
                }
            }
        }
        for row in self.height - 40..self.height - 16 {
            for column in 0..self.width / 2 {
                let is_ink = ((column / 3 * 7) ^ (row / 3 * 5)) % 3 == 0;
                picture[row * self.width + column] = [if is_ink { 235 } else { 20 }; 4];
            }
        }
        picture.into_flattened()
    }
}
