//! Menu bar icons and the animation between them. They are template images, so
//! they follow the menu bar colour.

use std::time::{Duration, Instant};

use egui::{Pos2, Rect, Vec2, pos2};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrayImage {
    /// Crop marks: the app at rest.
    Idle,
    /// Two sheets with a check mark.
    Copied,
    /// A check mark.
    Saved,
    /// Three dots: OCR is still being prepared.
    Working,
    /// A cross: OCR found no text.
    Nothing,
}

pub const SIZE: u32 = 36;

const CHANGE: Duration = Duration::from_millis(320);
const FRAME: Duration = Duration::from_millis(16);

impl TrayImage {
    pub fn rgba(self) -> Vec<u8> {
        blend(self, self, 1.0)
    }

    /// Whether the image covers a point, with its mark drawn up to `drawn` of its length.
    fn covers(self, p: Pos2, drawn: f32) -> bool {
        match self {
            TrayImage::Idle => {
                let marks = [
                    [pos2(12.5, 5.0), pos2(12.5, 24.5), pos2(32.0, 24.5)],
                    [pos2(5.0, 12.5), pos2(24.5, 12.5), pos2(24.5, 32.0)],
                ];
                marks.iter().any(|m| on_line(p, m, 3.0, 1.0))
            }
            TrayImage::Copied => {
                let front = Rect::from_min_max(pos2(12.5, 12.5), pos2(31.0, 31.0));
                let back = Rect::from_min_max(pos2(5.0, 5.0), pos2(23.5, 23.5));
                let check = [pos2(17.0, 22.0), pos2(20.5, 25.5), pos2(26.5, 18.0)];
                let from_front = from_box(p, front, 4.0);
                from_front.abs() <= 1.3
                    || (from_front > 3.5 && from_box(p, back, 4.0).abs() <= 1.3)
                    || on_line(p, &check, 2.8, drawn)
            }
            TrayImage::Saved => {
                let check = [pos2(7.0, 19.0), pos2(14.5, 26.5), pos2(29.0, 10.0)];
                on_line(p, &check, 3.6, drawn)
            }
            TrayImage::Working => {
                let dots = [pos2(8.0, 18.0), pos2(18.0, 18.0), pos2(28.0, 18.0)];
                dots.iter().any(|d| p.distance(*d) <= 2.8)
            }
            TrayImage::Nothing => {
                let strokes = [
                    [pos2(9.0, 9.0), pos2(27.0, 27.0)],
                    [pos2(27.0, 9.0), pos2(9.0, 27.0)],
                ];
                strokes.iter().any(|s| on_line(p, s, 3.4, drawn))
            }
        }
    }
}

/// One step of changing `from` into `to`, with `t` going from 0 to 1.
pub fn blend(from: TrayImage, to: TrayImage, t: f32) -> Vec<u8> {
    // The old image shrinks away while the new one grows; its mark is drawn last.
    let phase = |start: f32, end: f32| {
        let t = ((t - start) / (end - start)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t) // Ease in and out.
    };
    let (leaving, arriving, drawn) = (phase(0.0, 0.6), phase(0.2, 0.8), phase(0.5, 1.0));
    // Average 4 x 4 samples per pixel for smooth edges.
    const N: u32 = 4;
    let share = |count: u32| count as f32 / (N * N) as f32;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (mut old, mut new) = (0, 0);
            for i in 0..N * N {
                let sample = |i: u32, at: u32| at as f32 + (i as f32 + 0.5) / N as f32;
                let p = pos2(sample(i % N, x), sample(i / N, y));
                let center = pos2(18.0, 18.0);
                let scaled = |scale: f32| center + (p - center) / scale;
                old += from.covers(scaled(1.0 - 0.3 * leaving), 1.0) as u32;
                new += to.covers(scaled(0.7 + 0.3 * arriving), drawn) as u32;
            }
            let alpha = share(old) * (1.0 - leaving) + share(new) * arriving;
            rgba.extend([0, 0, 0, (alpha.min(1.0) * 255.0).round() as u8]);
        }
    }
    rgba
}

/// Changes the icon smoothly and, if it is not meant to stay, back again.
pub struct Animation {
    from: TrayImage,
    to: TrayImage,
    started: Instant,
    /// How long to show `to` before returning to rest.
    hold: Option<Duration>,
}

impl Animation {
    pub fn new(from: TrayImage, to: TrayImage, hold: Option<Duration>) -> Self {
        Self {
            from,
            to,
            started: Instant::now(),
            hold,
        }
    }

    /// The image it is showing or heading for.
    pub fn target(&self) -> TrayImage {
        self.to
    }

    /// The icon for this moment, and when to ask again; `None` once nothing will change.
    pub fn step(&mut self, now: Instant) -> (Vec<u8>, Option<Instant>) {
        if let Some(hold) = self.hold
            && now >= self.started + CHANGE + hold
        {
            *self = Self {
                from: self.to,
                to: TrayImage::Idle,
                started: now,
                hold: None,
            };
        }
        let elapsed = now.saturating_duration_since(self.started);
        let t = (elapsed.as_secs_f32() / CHANGE.as_secs_f32()).min(1.0);
        let next = if t < 1.0 {
            Some(now + FRAME)
        } else {
            self.hold.map(|hold| self.started + CHANGE + hold)
        };
        (blend(self.from, self.to, t), next)
    }
}

/// Whether a point is on a stroke along `points`, drawn up to `drawn` of its length.
fn on_line(p: Pos2, points: &[Pos2], width: f32, drawn: f32) -> bool {
    let total: f32 = points.windows(2).map(|s| s[0].distance(s[1])).sum();
    let mut left = total * drawn;
    points.windows(2).any(|s| {
        let along = s[1] - s[0];
        let reach = (left / along.length()).min(1.0);
        left -= along.length();
        if reach <= 0.0 {
            return false;
        }
        let t = ((p - s[0]).dot(along) / along.length_sq()).clamp(0.0, reach);
        p.distance(s[0] + along * t) <= width / 2.0
    })
}

/// Signed distance to the edge of a rounded rectangle; negative inside.
fn from_box(p: Pos2, r: Rect, radius: f32) -> f32 {
    let q = (p - r.center()).abs() - r.size() / 2.0 + Vec2::splat(radius);
    q.max(Vec2::ZERO).length() + q.x.max(q.y).min(0.0) - radius
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_animation_starts_and_ends_at_rest() {
        let hold = Duration::from_millis(100);
        let mut a = Animation::new(TrayImage::Idle, TrayImage::Copied, Some(hold));
        let mut now = a.started;
        let mut frames = Vec::new();
        loop {
            let (image, next) = a.step(now);
            frames.push(image);
            let Some(next) = next else { break };
            assert!(next > now, "always moves on");
            now = next;
        }
        let idle = TrayImage::Idle.rgba();
        assert_eq!((&frames[0], frames.last()), (&idle, Some(&idle)));
        assert!(frames.contains(&TrayImage::Copied.rgba()));
        assert!(frames.len() > 35, "{} frames", frames.len());
        // Smooth: no single frame makes up a large part of the change.
        let difference = |a: &[u8], b: &[u8]| -> u32 {
            a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as u32).sum()
        };
        let whole = difference(&idle, &TrayImage::Copied.rgba());
        let largest = frames.windows(2).map(|f| difference(&f[0], &f[1])).max();
        let largest = largest.unwrap();
        assert!(
            largest * 3 < whole,
            "one frame changes {largest} of {whole}"
        );
    }

    #[test]
    fn waiting_lasts_until_replaced() {
        let mut a = Animation::new(TrayImage::Idle, TrayImage::Working, None);
        let (image, next) = a.step(a.started + CHANGE);
        assert_eq!((image, next), (TrayImage::Working.rgba(), None));
        assert_eq!(a.target(), TrayImage::Working);
    }
}
