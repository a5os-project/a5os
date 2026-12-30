//! Lightning engraves the logo once the installation is complete. By then the
//! disk is synced and unmounted, so nothing waits for this and nothing depends
//! on it. The text below is already on screen. Any key skips to the end.
use super::{Frame, LOGO, LOGO_WIDTH, WHITE};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{Event, poll, read},
    execute, queue,
    style::{Color, Print, ResetColor, SetForegroundColor as Ink},
    terminal,
};
use std::io::{self, Write};
use std::time::{Duration, Instant};

// Everything follows the clock. A slow framebuffer shows fewer frames and
// still finishes on time.
const ETCH: f32 = 2.4;
const END: f32 = ETCH + 1.4;
const FRAME: Duration = Duration::from_millis(16);
// Rows below the logo in which sparks may land, above the line with the state.
const FLOOR: u16 = 2;

struct Heat {
    bolt: Color,
    glow: Color,
    hot: Color,
    warm: Color,
    ember: Color,
}

impl Heat {
    fn new(warm: Color) -> Self {
        if std::env::var("TERM").as_deref() == Ok("linux") {
            // console.rs gives these slots their colors.
            Self {
                bolt: Color::Cyan,
                glow: Color::Blue,
                hot: Color::Magenta,
                warm,
                ember: Color::DarkRed,
            }
        } else {
            Self {
                bolt: Color::AnsiValue(189),
                glow: Color::AnsiValue(69),
                hot: Color::AnsiValue(222),
                warm,
                ember: Color::AnsiValue(130),
            }
        }
    }
}

type Cell = Option<(char, Color)>;

struct Stone {
    x: u16,
    y: u16,
    shape: char,
    color: Color,
}

struct Spark {
    born: f32,
    x: f32,
    y: f32,
    dx: f32,
    dy: f32,
}

// Small and repeatable. Nothing here needs real randomness.
struct Dice(u32);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }

    fn pick(&mut self, len: usize) -> usize {
        (self.roll() * len as f32) as usize % len
    }
}

struct Scene {
    width: u16,
    height: u16,
    heat: Heat,
    stones: Vec<Stone>,
    struck: Vec<f32>,
    sparks: Vec<Spark>,
    dice: Dice,
    last: f32,
}

impl Scene {
    fn new(frame: &Frame, seed: u32) -> Self {
        let left = frame.left + (frame.width - LOGO_WIDTH) / 2;
        let mut stones = Vec::new();
        for (row, (a, five, os)) in (0..).zip(LOGO) {
            let mut x = left;
            for (part, color) in [(a, WHITE), (five, frame.accent), (os, WHITE)] {
                for shape in part.chars() {
                    if shape != ' ' {
                        stones.push(Stone {
                            x,
                            y: frame.top + row,
                            shape,
                            color,
                        });
                    }
                    x += 1;
                }
            }
        }
        let mut dice = Dice(seed | 1);
        let stones = wander(stones, &mut dice);
        Self {
            width: frame.size.0,
            height: frame.top + LOGO.len() as u16 + FLOOR,
            heat: Heat::new(frame.accent),
            stones,
            struck: Vec::new(),
            sparks: Vec::new(),
            dice,
            last: 0.0,
        }
    }

    fn advance(&mut self, now: f32) {
        let step = (now - self.last).clamp(0.0, 0.1);
        self.last = now;
        for spark in &mut self.sparks {
            spark.x += spark.dx * step;
            spark.y += spark.dy * step;
            spark.dy += 38.0 * step;
        }
        let floor = f32::from(self.height);
        self.sparks
            .retain(|spark| now - spark.born < 0.75 && spark.y < floor);
        let due = (now / ETCH * self.stones.len() as f32) as usize;
        while self.struck.len() < due.min(self.stones.len()) {
            let stone = &self.stones[self.struck.len()];
            self.struck.push(now);
            for _ in 0..2 {
                self.sparks.push(Spark {
                    born: now - 0.2 * self.dice.roll(),
                    x: f32::from(stone.x) + 0.5,
                    y: f32::from(stone.y) + 0.5,
                    dx: 44.0 * (self.dice.roll() - 0.5),
                    dy: -11.0 * self.dice.roll(),
                });
            }
        }
    }

    fn draw(&mut self, now: f32) -> Vec<Cell> {
        let width = usize::from(self.width);
        let mut cells = vec![None; width * usize::from(self.height)];
        let place = |x: f32, y: f32| {
            (x >= 0.0 && y >= 0.0 && x < f32::from(self.width) && y < f32::from(self.height))
                .then(|| y as usize * width + x as usize)
        };
        for spark in &self.sparks {
            let (shape, color) = match now - spark.born {
                ..0.12 => ('*', self.heat.bolt),
                ..0.3 => ('*', self.heat.hot),
                ..0.5 => ('.', self.heat.warm),
                _ => ('.', self.heat.ember),
            };
            if let Some(at) = place(spark.x, spark.y) {
                cells[at] = Some((shape, color));
            }
        }
        // Sparks fall behind the letters. Fresh metal glows, then cools.
        for (stone, struck) in self.stones.iter().zip(&self.struck) {
            let color = match now - struck {
                ..0.06 => self.heat.bolt,
                ..0.2 => self.heat.hot,
                ..0.4 => self.heat.warm,
                _ => stone.color,
            };
            cells[usize::from(stone.y) * width + usize::from(stone.x)] = Some((stone.shape, color));
        }
        if self.struck.len() < self.stones.len()
            && let Some(target) = self.struck.len().checked_sub(1).map(|i| &self.stones[i])
        {
            // The bolt keeps one path for a few frames. A new one every frame
            // would flicker instead of strike.
            let mut dice = Dice(((now / 0.07) as u32 + 1).wrapping_mul(0x9e37_79b9) | 1);
            let mut x = i32::from(target.x);
            for y in (0..target.y).rev() {
                let (turn, shape) = match dice.pick(5) {
                    0 | 1 => (1, '/'),
                    2 => (-1, '\\'),
                    _ => (0, '|'),
                };
                x += turn;
                let color = if target.y - y < 4 {
                    self.heat.bolt
                } else {
                    self.heat.glow
                };
                if let Some(at) = place(x as f32, f32::from(y)) {
                    cells[at] = Some((shape, color));
                }
                // Now and then a short branch leaves the main bolt.
                if dice.pick(6) == 0 {
                    for reach in 1..=1 + dice.pick(3) as i32 {
                        let (bx, by) = (x + turn.signum() * reach + reach, i32::from(y) + reach);
                        if by < i32::from(target.y)
                            && let Some(at) = place(bx as f32, by as f32)
                            && cells[at].is_none()
                        {
                            cells[at] = Some(('\\', self.heat.glow));
                        }
                    }
                }
            }
        }
        cells
    }

    fn finished(&mut self) -> Vec<Cell> {
        self.struck.resize(self.stones.len(), 0.0);
        self.sparks.clear();
        self.draw(END)
    }
}

// Follow each letter from cell to neighboring cell in a random direction, and
// go back to the last branch at a dead end. This looks like something burning
// its way through instead of a printer filling lines.
fn wander(mut left: Vec<Stone>, dice: &mut Dice) -> Vec<Stone> {
    left.sort_by_key(|stone| (stone.x, stone.y));
    let mut path: Vec<Stone> = Vec::with_capacity(left.len());
    let mut back = Vec::new();
    while !left.is_empty() {
        let next = loop {
            let Some(&from) = back.last() else {
                break 0;
            };
            let from: &Stone = &path[from];
            let near: Vec<_> = (0..left.len())
                .filter(|&i| left[i].x.abs_diff(from.x) <= 1 && left[i].y.abs_diff(from.y) <= 1)
                .collect();
            if near.is_empty() {
                back.pop();
            } else {
                break near[dice.pick(near.len())];
            }
        };
        back.push(path.len());
        path.push(left.remove(next));
    }
    path
}

fn paint(out: &mut impl Write, width: u16, old: &[Cell], new: &[Cell]) -> io::Result<()> {
    let mut at = None;
    for (i, cell) in new.iter().enumerate() {
        if old.get(i) == Some(cell) {
            continue;
        }
        if at != Some(i) {
            let width = usize::from(width);
            queue!(out, MoveTo((i % width) as u16, (i / width) as u16))?;
        }
        match cell {
            Some((shape, color)) => queue!(out, Ink(*color), Print(shape))?,
            None => queue!(out, Print(' '))?,
        }
        at = Some(i + 1);
    }
    out.flush()
}

pub(super) fn fits(frame: &Frame) -> bool {
    frame.title >= 8
}

/// Expects the frame on screen without its logo. Leaves it there with the logo.
pub(super) fn play(frame: &Frame, out: &mut impl Write) -> io::Result<()> {
    let raw = terminal::is_raw_mode_enabled()?;
    if !raw {
        terminal::enable_raw_mode()?;
    }
    let seed = std::time::SystemTime::UNIX_EPOCH
        .elapsed()
        .map_or(1, |time| time.subsec_nanos());
    let mut scene = Scene::new(frame, seed);
    let mut shown = vec![None; usize::from(scene.width) * usize::from(scene.height)];
    let start = Instant::now();
    let mut watch = || -> io::Result<()> {
        queue!(out, Hide)?;
        loop {
            let now = start.elapsed().as_secs_f32();
            if now >= END {
                return Ok(());
            }
            scene.advance(now);
            let cells = scene.draw(now);
            paint(out, scene.width, &shown, &cells)?;
            shown = cells;
            if poll(FRAME)? && matches!(read()?, Event::Key(_) | Event::Resize(..)) {
                return Ok(());
            }
        }
    };
    let result = watch();
    let logo = scene.finished();
    let last =
        paint(out, scene.width, &shown, &logo).and_then(|()| execute!(out, ResetColor, Show));
    if !raw {
        terminal::disable_raw_mode()?;
    }
    result.and(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(size: (u16, u16)) -> Frame {
        Frame::new(size, Color::Yellow)
    }

    #[test]
    fn every_cell_is_struck_once_and_ends_as_the_logo() {
        let frame = frame((215, 45));
        let mut scene = Scene::new(&frame, 7);
        let expected: usize = LOGO
            .iter()
            .flat_map(|(a, five, os)| [a, five, os])
            .map(|part| part.chars().filter(|c| *c != ' ').count())
            .sum();
        let places: std::collections::HashSet<_> = scene
            .stones
            .iter()
            .map(|stone| (stone.x, stone.y))
            .collect();
        assert_eq!((scene.stones.len(), places.len()), (expected, expected));
        let mut now = 0.0;
        while now < END {
            scene.advance(now);
            scene.draw(now);
            now += 0.016;
        }
        assert_eq!(scene.struck.len(), expected);
        assert!(scene.sparks.is_empty(), "sparks outlive the end");
        // Whether it ran to the end or was skipped, the same logo remains.
        let (full, mut skipped) = (scene.finished(), Scene::new(&frame, 9));
        skipped.advance(0.3);
        assert!(full == skipped.finished());
        let mut lines = Frame::new((215, 45), Color::Yellow);
        lines.header("", None);
        for (row, line) in super::super::tests::rows(&lines)
            .iter()
            .take(LOGO.len())
            .enumerate()
        {
            let at = (usize::from(frame.top) + row) * 215 + usize::from(frame.left);
            let drawn: String = full[at..at + usize::from(frame.width)]
                .iter()
                .map(|cell| cell.map_or(' ', |(shape, _)| shape))
                .collect();
            assert_eq!(&drawn, line);
        }
    }

    #[test]
    fn slow_frames_and_screen_edges_are_safe() {
        for size in [(60, 35), (100, 37), (480, 135)] {
            let frame = frame(size);
            assert!(fits(&frame), "{size:?}");
            let mut scene = Scene::new(&frame, 3);
            assert!(scene.height < frame.top + frame.title);
            for now in [0.0, 0.9, 1.0, 2.39, 5.0] {
                scene.advance(now);
                scene.draw(now);
            }
        }
        assert!(!fits(&frame((80, 25))));
    }
}
