//! Easing curves and an animated value. Time is a caller-supplied millisecond clock
//! (any monotonic origin), so nothing here reads the system clock.

use serde::Deserialize;

/// CSS-style cubic Bezier from (0,0) to (1,1), written `[x1, y1, x2, y2]` in TOML.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(from = "[f32; 4]")]
pub struct Curve {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl From<[f32; 4]> for Curve {
    fn from([x1, y1, x2, y2]: [f32; 4]) -> Self {
        Self { x1, y1, x2, y2 }
    }
}

impl Curve {
    /// Eased progress for linear progress `t`; `t` is clamped to 0..1.
    pub fn ease(&self, t: f32) -> f32 {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }
        let axis = |a: f32, b: f32, s: f64| {
            let r = 1.0 - s;
            3.0 * r * r * s * f64::from(a) + 3.0 * r * s * s * f64::from(b) + s * s * s
        };
        // Bisection, not Newton: the entrance curve has dx/ds = 0 at the start.
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..32 {
            let mid = (lo + hi) / 2.0;
            if axis(self.x1, self.x2, mid) < f64::from(t) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        axis(self.y1, self.y2, (lo + hi) / 2.0) as f32
    }

    /// The motion from `from` to `to` over `ms` as straight pieces with strictly increasing
    /// start times, cut at even steps of the Bezier parameter. The caller ends the animation
    /// at `ms` with `to`. Empty when there is nothing to animate.
    pub fn pieces(&self, from: f32, to: f32, ms: f32) -> Vec<Piece> {
        const STEPS: u32 = 16;
        let mut out = Vec::new();
        if ms.is_nan() || ms <= 0.0 || from == to {
            return out;
        }
        let axis = |a: f32, b: f32, s: f64| {
            let r = 1.0 - s;
            3.0 * r * r * s * f64::from(a) + 3.0 * r * s * s * f64::from(b) + s * s * s
        };
        let (from, delta) = (f64::from(from), f64::from(to) - f64::from(from));
        let (mut at_s, mut value) = (0.0, from);
        for i in 1..=STEPS {
            let s = f64::from(i) / f64::from(STEPS);
            let next_at = axis(self.x1, self.x2, s).clamp(0.0, 1.0) * f64::from(ms) / 1000.0;
            // A step that takes no time, or goes back, is joined to the one after it.
            if next_at <= at_s {
                continue;
            }
            let next = from + delta * axis(self.y1, self.y2, s);
            out.push(Piece {
                at_s,
                value: value as f32,
                per_s: ((next - value) / (next_at - at_s)) as f32,
            });
            (at_s, value) = (next_at, next);
        }
        out
    }
}

/// One straight piece of an animation: from `at_s` seconds the value starts at `value`
/// and changes by `per_s` each second, until the next piece.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub at_s: f64,
    pub value: f32,
    pub per_s: f32,
}

/// Panels and docks move only with "Animation effects" on, on a local screen, with a GPU.
pub fn allowed(animations_on: bool, remote: bool, software: bool) -> bool {
    animations_on && !remote && !software
}

/// A value that eases to its target and can be redirected at any time.
#[derive(Debug, Clone)]
pub struct Animated {
    from: f32,
    to: f32,
    start_ms: f64,
    duration_ms: f32,
    curve: Curve,
    reduced: bool,
}

impl Animated {
    /// At rest at `value`. With `reduced_motion`, every change is immediate.
    pub fn new(value: f32, reduced_motion: bool) -> Self {
        Self {
            from: value,
            to: value,
            start_ms: 0.0,
            duration_ms: 0.0,
            curve: Curve::from([0.0, 0.0, 1.0, 1.0]),
            reduced: reduced_motion,
        }
    }

    /// Heads for `to` from wherever the value is at `now_ms`. Repeating the current
    /// target does nothing, so it is safe to call on every pointer event.
    pub fn retarget(&mut self, now_ms: f64, to: f32, duration_ms: f32, curve: Curve) {
        if to == self.to {
            return;
        }
        self.from = self.value(now_ms);
        self.to = to;
        self.start_ms = now_ms;
        self.duration_ms = if self.reduced { 0.0 } else { duration_ms };
        self.curve = curve;
    }

    /// Follows the system setting. Turning it on finishes a running animation at once.
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced = reduced;
        if reduced {
            self.duration_ms = 0.0;
        }
    }

    pub fn value(&self, now_ms: f64) -> f32 {
        if self.settled(now_ms) {
            return self.to;
        }
        let t = (now_ms - self.start_ms) / f64::from(self.duration_ms);
        self.from + (self.to - self.from) * self.curve.ease(t as f32)
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    /// True once `value` is exactly the target. Draw one frame at that time, then stop.
    pub fn settled(&self, now_ms: f64) -> bool {
        self.duration_ms <= 0.0 || now_ms - self.start_ms >= f64::from(self.duration_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    #[test]
    fn easing_endpoints_and_monotonicity() {
        let m = Theme::default().motion;
        for c in [m.entrance, m.r#move, Curve::from([1.0, 0.0, 0.0, 1.0])] {
            assert_eq!((c.ease(0.0), c.ease(1.0)), (0.0, 1.0));
            assert_eq!((c.ease(-1.0), c.ease(2.0)), (0.0, 1.0));
            let mut last = 0.0;
            for i in 1..=10_000 {
                let v = c.ease(i as f32 / 10_000.0);
                assert!((last..=1.0).contains(&v), "{c:?} at {i}: {last} -> {v}");
                last = v;
            }
        }
        // Closed form for (0,0,0,1): x = s^3, y = 3s^2 - 2s^3; at s = 0.5, x = 0.125, y = 0.5.
        assert!((m.entrance.ease(0.125) - 0.5).abs() < 1e-5);
        assert!((Curve::from([0.3, 0.3, 0.7, 0.7]).ease(0.37) - 0.37).abs() < 1e-5);
    }

    #[test]
    fn retarget_does_not_jump() {
        let m = Theme::default().motion;
        let mut a = Animated::new(0.0, false);
        a.retarget(1000.0, 100.0, 250.0, m.entrance);
        for (now, to) in [
            (1040.0, 0.0),
            (1055.5, 300.0),
            (1055.5, -20.0),
            (1200.0, 100.0),
        ] {
            let before = a.value(now);
            assert!(!a.settled(now));
            a.retarget(now, to, 167.0, m.r#move);
            assert_eq!(a.value(now), before);
            assert!((a.value(now + 0.01) - before).abs() < 0.1);
        }
    }

    #[test]
    fn settles_exactly_and_repeated_target_does_not_restart() {
        let c = Theme::default().motion.entrance;
        let mut a = Animated::new(0.0, false);
        assert!(a.settled(0.0));
        a.retarget(0.0, 0.3, 83.0, c);
        a.retarget(50.0, 0.3, 83.0, c);
        assert!(!a.settled(82.9));
        assert!(a.settled(83.0));
        assert_eq!((a.value(83.0), a.value(1e9)), (0.3, 0.3));
    }

    #[test]
    fn reduced_motion_is_immediate() {
        let c = Theme::default().motion.entrance;
        let mut a = Animated::new(0.0, true);
        a.retarget(5.0, 1.0, 250.0, c);
        assert!(a.settled(5.0) && a.value(5.0) == 1.0);

        let mut b = Animated::new(0.0, false);
        b.retarget(5.0, 1.0, 250.0, c);
        b.set_reduced_motion(true);
        assert!(b.settled(6.0) && b.value(6.0) == 1.0);
    }

    /// The value `pieces` give at `at_s`, ending at `to` as the caller does.
    fn played(p: &[Piece], to: f32, ms: f32, at_s: f64) -> f32 {
        if at_s >= f64::from(ms) / 1000.0 {
            return to;
        }
        let piece = p.iter().rev().find(|p| p.at_s <= at_s).unwrap();
        piece.value + piece.per_s * (at_s - piece.at_s) as f32
    }

    #[test]
    fn pieces_follow_the_curve() {
        let m = Theme::default().motion;
        for c in [m.entrance, m.r#move] {
            for (from, to) in [(0.0, 1.0), (1.0, 0.0), (8.0, 0.0), (-8.0, 0.0)] {
                for ms in [m.flyout_in, m.flyout_out] {
                    let p = c.pieces(from, to, ms);
                    assert_eq!(p.len(), 16);
                    assert_eq!((p[0].at_s, p[0].value), (0.0, from));
                    assert!(p.windows(2).all(|w| w[0].at_s < w[1].at_s), "{p:?}");

                    let end = f64::from(ms) / 1000.0;
                    let last = p[p.len() - 1];
                    assert!(last.at_s < end);
                    let reached = last.value + last.per_s * (end - last.at_s) as f32;
                    let tolerance = (to - from).abs() * 0.005;
                    assert!((reached - to).abs() < 1e-4, "{reached} != {to}");

                    for i in 0..=1000 {
                        let t = i as f32 / 1000.0;
                        let got = played(&p, to, ms, end * f64::from(i) / 1000.0);
                        let want = from + (to - from) * c.ease(t);
                        assert!((got - want).abs() <= tolerance, "{c:?} {t}: {got} {want}");
                    }
                }
            }
        }
    }

    #[test]
    fn pieces_are_empty_when_nothing_moves() {
        let c = Theme::default().motion.entrance;
        for ms in [0.0, -1.0, f32::NAN] {
            assert!(c.pieces(0.0, 1.0, ms).is_empty(), "{ms}");
        }
        assert!(c.pieces(0.5, 0.5, 250.0).is_empty());
    }

    #[test]
    fn pieces_skip_time_steps_that_do_not_increase() {
        // Outside what a theme accepts: x stands at 0 or 1, or goes back.
        for c in [
            [-2.0, 0.0, -2.0, 1.0],
            [3.0, 0.0, 3.0, 1.0],
            [3.0, 0.0, -2.0, 1.0],
        ] {
            let p = Curve::from(c).pieces(0.0, 1.0, 250.0);
            assert!(!p.is_empty() && p.len() < 16, "{c:?}: {}", p.len());
            assert_eq!(p[0].at_s, 0.0);
            assert!(p.windows(2).all(|w| w[0].at_s < w[1].at_s), "{c:?}");
            assert!(p.iter().all(|p| p.at_s < 0.25 && p.per_s.is_finite()));
        }
    }

    #[test]
    fn motion_is_allowed_only_on_a_local_animated_gpu_screen() {
        for (animations_on, remote, software, want) in [
            (true, false, false, true),
            (false, false, false, false),
            (true, true, false, false),
            (true, false, true, false),
            (false, true, false, false),
            (false, false, true, false),
            (true, true, true, false),
            (false, true, true, false),
        ] {
            assert_eq!(allowed(animations_on, remote, software), want);
        }
    }
}
