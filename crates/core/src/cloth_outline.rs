//! The outline a cloth lies over (see [`crate::cloth`]): its largest
//! closed part as a fine polyline running anticlockwise (y up), any number
//! of nodes, measured by length; where it turns sharply; and the four
//! points of it that are the cloth's corners, chosen on their own or put
//! by hand, and the Coons patch over the four sides between them.

use crate::geometry::{BezPath, PathEl, Point, Rect, Vec2};
use kurbo::ParamCurve as _;

/// How sharply an outline must turn at a node for the node to count as a
/// corner of its own (degrees between the way in and the way out).
const SHARP_DEGREES: f64 = 25.0;
/// The most sharp nodes weighed as corners, the sharpest kept.
const MAX_SHARP: usize = 16;
/// Points along the outline tried as a corner where the outline has too
/// few sharp nodes.
const TRIAL_POINTS: usize = 48;
/// How far either side of a node, as a share of the outline's length, the
/// way in and the way out are measured: a corner drawn by hand as a few
/// nodes close together turns as one, and a tiny wobble between nodes a
/// hair apart does not count as a turn at all.
const TURN_REACH: f64 = 0.02;
/// The least share of the outline's length between two corners: the
/// cloth's sides never shrink to nothing, yet a corner can be put on each
/// end of a short side (the narrow tip of a tower, a thirtieth of the
/// outline).
const MIN_SIDE: f64 = 0.005;
/// What a four loses, as a share of the most any four encloses, for how
/// much more one side bends away from straight than the side across from
/// it (as a share of the outline's box's diagonal): a sheet folded round
/// a box shows its bends on two facing sides (the top and the bottom), so
/// of six sharp nodes the four that leave a bend on each of two facing
/// sides are its corners, though another four may enclose a little more.
const UNEVEN_COST: f64 = 1.0;
/// Fours enclosing less than this share of the most any four encloses are
/// not weighed for their bends (nor kept).
const UNEVEN_FLOOR: f64 = 0.8;

/// Nodes where an outline turns sharply, each with how sharply (0 to 2).
type SharpNodes = Vec<(usize, f64)>;

/// A closed outline as a polyline, measured by length.
pub struct Ring {
    pts: Vec<Point>,
    /// `cum[i]`: the length from `pts[0]` to `pts[i]`; one more entry than
    /// points, the last the whole length.
    cum: Vec<f64>,
    /// The sharp nodes: (index in `pts`, how sharply it turns, 0 to 2).
    sharp: SharpNodes,
    /// Sharp nodes left out of `sharp` for a sharper one near them: the
    /// two ends of a short side, which stand as corners of their own when
    /// the outline has too few others.
    crowded: SharpNodes,
}

impl Ring {
    /// The largest closed part of `path` with an area, or None.
    pub fn new(path: &BezPath) -> Option<Ring> {
        let b = {
            use crate::geometry::Shape as _;
            path.bounding_box()
        };
        let diag = (b.width().powi(2) + b.height().powi(2)).sqrt();
        if !diag.is_finite() || diag < 1e-9 {
            return None;
        }
        let step = diag / 400.0;
        let mut best: Option<(f64, Vec<Point>, Vec<usize>)> = None;
        for (pts, nodes) in parts(path, step) {
            if pts.len() < 3 {
                continue;
            }
            let a = area(&pts);
            if a.is_finite()
                && a.abs() > 1e-12
                && best.as_ref().is_none_or(|(b, ..)| a.abs() > b.abs())
            {
                best = Some((a, pts, nodes));
            }
        }
        let (a, mut pts, mut nodes) = best?;
        // Anticlockwise, y up.
        if a < 0.0 {
            let n = pts.len();
            pts.reverse();
            for i in nodes.iter_mut() {
                *i = n - 1 - *i;
            }
        }
        let n = pts.len();
        let mut cum = Vec::with_capacity(n + 1);
        let mut len = 0.0;
        cum.push(0.0);
        for i in 0..n {
            len += (pts[(i + 1) % n] - pts[i]).hypot();
            cum.push(len);
        }
        if len < 1e-9 {
            return None;
        }
        nodes.sort_unstable();
        nodes.dedup();
        let mut ring = Ring {
            pts,
            cum,
            sharp: Vec::new(),
            crowded: Vec::new(),
        };
        (ring.sharp, ring.crowded) = ring.sharp_nodes(&nodes);
        Some(ring)
    }

    /// The nodes among `nodes` where the outline turns sharply, each with
    /// how sharply (0 to 2): the way in and the way out are measured over
    /// [`TURN_REACH`] of the outline either side, and of sharp nodes closer
    /// together than that only the sharpest stands for them all; the others
    /// come second.
    fn sharp_nodes(&self, nodes: &[usize]) -> (SharpNodes, SharpNodes) {
        let total = self.length();
        let reach = total * TURN_REACH;
        let limit = 1.0 - SHARP_DEGREES.to_radians().cos();
        let turns: Vec<(usize, f64)> = nodes
            .iter()
            .filter_map(|&i| {
                let s = *self.cum.get(i)?;
                let p = self.at(s);
                let (din, dout) = (p - self.at(s - reach), self.at(s + reach) - p);
                let l = din.hypot() * dout.hypot();
                if l < 1e-18 {
                    return None;
                }
                let turn = 1.0 - din.dot(dout) / l;
                (turn > limit).then_some((i, turn))
            })
            .collect();
        // The sharpest of each cluster: a node stays when no node sharper
        // than it (or as sharp and earlier) lies within reach.
        turns.iter().partition(|(i, turn)| {
            turns.iter().all(|(j, other)| {
                j == i
                    || round_gap(self.cum[*i], self.cum[*j], total) > reach
                    || *other < *turn
                    || (*other == *turn && j > i)
            })
        })
    }

    /// The outline's points, anticlockwise.
    pub fn polyline(&self) -> &[Point] {
        &self.pts
    }

    /// The whole length round.
    pub fn length(&self) -> f64 {
        self.cum.last().copied().unwrap_or(0.0)
    }

    /// The point `s` along the outline from its first point (any `s`,
    /// taken round).
    pub fn at(&self, s: f64) -> Point {
        let total = self.length();
        let n = self.pts.len();
        if n == 0 || total <= 0.0 || !s.is_finite() {
            return self.pts.first().copied().unwrap_or(Point::ZERO);
        }
        let s = s.rem_euclid(total);
        let i = self
            .cum
            .partition_point(|c| *c <= s)
            .saturating_sub(1)
            .min(n - 1);
        let (l0, l1) = (self.cum[i], self.cum[i + 1]);
        let t = if l1 - l0 > 1e-15 {
            (s - l0) / (l1 - l0)
        } else {
            0.0
        };
        self.pts[i].lerp(self.pts[(i + 1) % n], t)
    }

    /// How far along the outline its point nearest `p` lies.
    pub fn nearest(&self, p: Point) -> f64 {
        let n = self.pts.len();
        let mut best = (f64::INFINITY, 0.0);
        for i in 0..n {
            let (a, b) = (self.pts[i], self.pts[(i + 1) % n]);
            let ab = b - a;
            let l2 = ab.hypot2();
            let t = if l2 > 1e-18 {
                ((p - a).dot(ab) / l2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let d = (a.lerp(b, t) - p).hypot2();
            if d < best.0 {
                best = (d, self.cum[i] + t * (self.cum[i + 1] - self.cum[i]));
            }
        }
        best.1
    }

    /// The four corners chosen on their own, as lengths along the outline
    /// in order round it, the first the cloth's bottom-left:
    /// - four or more sharp nodes: the four of them (the sharpest
    ///   [`MAX_SHARP`]) that enclose the most, so a notch or a small
    ///   bump in a side is passed over;
    /// - one to three: those, and the points of the outline that enclose
    ///   the most with them (a page with one rounded corner);
    /// - none (an ellipse, a rounded rectangle, turned or not): the four
    ///   points enclosing the most, settled onto the middle of each round
    ///   corner; of four that enclose about as much (an ellipse), those
    ///   nearest the corners of the outline's box.
    ///
    /// The first corner is then the one from which the side to the next
    /// runs most nearly to the right, so the contents stand as upright as
    /// the outline lets them.
    pub fn auto_corners(&self) -> [f64; 4] {
        self.corners_among(&[])
    }

    /// [`Ring::auto_corners`], with the points `known` (where the creases
    /// bounding a face meet its outline or one another) weighed as corners
    /// with its sharp nodes, however little the outline turns at them: a
    /// box's lid seen from low down turns little at its corner over an
    /// upright edge. Of them all, the four that enclose the most are the
    /// corners, so a crease ending partway along a side (a sleeve's seam
    /// on a shirt's side) does not cut the side short.
    pub fn corners_with(&self, known: &[Point]) -> [f64; 4] {
        let known: Vec<f64> = known.iter().map(|p| self.nearest(*p)).collect();
        self.corners_among(&known)
    }

    /// The corners chosen among the sharp nodes and the lengths `known`.
    fn corners_among(&self, known: &[f64]) -> [f64; 4] {
        let total = self.length();
        let at = |s: f64| self.at(s);
        let mut sharp = self.sharp.clone();
        sharp.sort_by(|a, b| b.1.total_cmp(&a.1));
        sharp.truncate(MAX_SHARP);
        // Too few corners apart: the sharp ends of a short side (a narrow
        // tip) stand on their own, the sharpest first, rather than a point
        // tried along a side far from them. A node beside a corner already
        // taken counts only where the outline still turns sharply when
        // seen from no further than halfway to that corner: the nodes along
        // the sides running into a very sharp tip turn sharply only for
        // the tip within their reach, and are the same corner.
        if sharp.len() < 4 {
            let mut crowded = self.crowded.clone();
            crowded.sort_by(|a, b| b.1.total_cmp(&a.1));
            let limit = 1.0 - SHARP_DEGREES.to_radians().cos();
            for c in crowded {
                if sharp.len() >= 4 {
                    break;
                }
                let s = self.cum[c.0];
                let gap = sharp
                    .iter()
                    .map(|(i, _)| round_gap(self.cum[*i], s, total))
                    .fold(total, f64::min);
                if gap >= total * MIN_SIDE && self.turn(s, gap / 2.0) > limit {
                    sharp.push(c);
                }
            }
        }
        let mut fixed: Vec<f64> = sharp.iter().map(|(i, _)| self.cum[*i]).collect();
        for s in known {
            if s.is_finite()
                && fixed
                    .iter()
                    .all(|f| round_gap(*f, *s, total) >= total * MIN_SIDE)
            {
                fixed.push(*s);
            }
        }
        fixed.sort_by(f64::total_cmp);
        let boxed = self.box_points();
        let diag = (boxed[2] - boxed[0]).hypot().max(1e-9);
        let bend = |a: f64, b: f64| self.bend(a, b) / diag;
        let with_points =
            |s: &[f64]| -> Vec<(f64, Point)> { s.iter().map(|x| (*x, at(*x))).collect() };
        let picked: Vec<f64> = if fixed.len() >= 4 {
            pick_four(&with_points(&fixed), &[], &boxed, &bend)
        } else {
            // Fewer to try when all four are to be found: every four of
            // them is weighed.
            let n = if fixed.is_empty() {
                TRIAL_POINTS * 2 / 3
            } else {
                TRIAL_POINTS
            };
            let gap = total * 0.02;
            let trials: Vec<f64> = (0..n)
                .map(|k| total * k as f64 / n as f64)
                .filter(|s| fixed.iter().all(|f| round_gap(*s, *f, total) > gap))
                .collect();
            pick_four(&with_points(&fixed), &with_points(&trials), &boxed, &bend)
        };
        let mut four = if picked.len() == 4 {
            [picked[0], picked[1], picked[2], picked[3]]
        } else {
            self.box_corners()
        };
        sort_round(&mut four, total);
        if fixed.len() < 4 {
            let keep = four.map(|s| fixed.iter().any(|f| round_gap(s, *f, total) < 1e-9));
            settle(&mut four, keep, total, at);
            sort_round(&mut four, total);
        }
        upright(four, total, at)
    }

    /// How sharply the outline turns at length `s` along it, the way in
    /// and the way out measured over `reach` either side (0 to 2; 0 where
    /// it cannot be told).
    pub fn turn(&self, s: f64, reach: f64) -> f64 {
        let p = self.at(s);
        let (din, dout) = (p - self.at(s - reach), self.at(s + reach) - p);
        let l = din.hypot() * dout.hypot();
        if l < 1e-18 {
            return 0.0;
        }
        1.0 - din.dot(dout) / l
    }

    /// How far the outline between `a` and `b` (lengths along it, `b`
    /// after `a` going round) strays from the straight line between its
    /// ends, at most.
    fn bend(&self, a: f64, b: f64) -> f64 {
        let total = self.length();
        let (pa, pb) = (self.at(a), self.at(b));
        let d = pb - pa;
        let l = d.hypot();
        let span = (b - a).rem_euclid(total);
        let a = a.rem_euclid(total);
        let n = self.pts.len();
        let first = self.cum.partition_point(|c| *c <= a) % n.max(1);
        let mut most = 0.0f64;
        let mut i = first;
        for _ in 0..n {
            if (self.cum[i] - a).rem_euclid(total) >= span {
                break;
            }
            let q = self.pts[i] - pa;
            let off = if l > 1e-12 {
                (q.x * d.y - q.y * d.x).abs() / l
            } else {
                q.hypot()
            };
            most = most.max(off);
            i = (i + 1) % n;
        }
        most
    }

    /// The corners of the outline's box: bottom-left, bottom-right,
    /// top-right, top-left.
    fn box_points(&self) -> [Point; 4] {
        let b = Rect::from_points(self.pts[0], self.pts[0]);
        let b = self.pts.iter().fold(b, |r, p| r.union_pt(*p));
        [
            Point::new(b.x0, b.y0),
            Point::new(b.x1, b.y0),
            Point::new(b.x1, b.y1),
            Point::new(b.x0, b.y1),
        ]
    }

    /// The outline's points nearest the corners of its box, in order.
    fn box_corners(&self) -> [f64; 4] {
        self.box_points().map(|q| self.nearest(q))
    }

    /// The point of the outline at each corner, for the length `s`.
    pub fn points(&self, s: [f64; 4]) -> [Point; 4] {
        s.map(|x| self.at(x))
    }

    /// The corners put by hand: each the point of the outline nearest the
    /// one given, the first staying first and the rest in order round from
    /// it (one dragged past another swaps places with it).
    pub fn corners_near(&self, points: &[Point; 4]) -> [f64; 4] {
        let total = self.length();
        let s = points.map(|p| self.nearest(p));
        let first = s[0];
        let mut rest = [s[1], s[2], s[3]].map(|x| (x - first).rem_euclid(total));
        rest.sort_by(f64::total_cmp);
        // Two put on the same spot (or a corner dragged onto another) would
        // leave a side of no length, and the contents squeezed into it:
        // each is kept a little way on from the one before.
        let gap = total * MIN_SIDE;
        rest[0] = rest[0].max(gap);
        rest[1] = rest[1].max(rest[0] + gap);
        rest[2] = rest[2].max(rest[1] + gap).min(total - gap);
        rest[1] = rest[1].min(rest[2] - gap);
        rest[0] = rest[0].min(rest[1] - gap);
        [first, first + rest[0], first + rest[1], first + rest[2]]
    }
}

/// The gap between two lengths along a loop of length `total`.
impl Ring {
    /// The four corners at the outline's points nearest `pts`, put in
    /// order round it and turned as [`Ring::auto_corners`] turns its own.
    /// None when one of them lies further than `reach` from the outline
    /// (the creases moved since they were put), or two are closer along
    /// it than [`MIN_SIDE`] of it.
    pub fn corners_at(&self, pts: &[Point; 4], reach: f64) -> Option<[f64; 4]> {
        let total = self.length();
        if total.is_nan() || total <= 0.0 {
            return None;
        }
        let mut s = [0.0; 4];
        for (k, p) in pts.iter().enumerate() {
            if !(p.x.is_finite() && p.y.is_finite()) {
                return None;
            }
            s[k] = self.nearest(*p);
            if (self.at(s[k]) - *p).hypot() > reach {
                return None;
            }
        }
        sort_round(&mut s, total);
        let ends = [s[0], s[1], s[2], s[3], s[0] + total];
        let apart = (0..4).all(|j| ends[j + 1] - ends[j] >= total * MIN_SIDE);
        apart.then(|| upright(s, total, |x| self.at(x)))
    }

    /// The corners `s` (in order round the outline) with the one nearest
    /// `p` along the outline, and not in `taken`, moved onto the outline's
    /// point nearest `p`: which one, and the four. None when `p` lies
    /// further than `reach` from the outline, or the four would no longer
    /// go round in order, the two sides from the one moved each at least
    /// [`MIN_SIDE`] of it.
    pub fn corner_put(
        &self,
        s: [f64; 4],
        p: Point,
        reach: f64,
        taken: [bool; 4],
    ) -> Option<(usize, [f64; 4])> {
        let total = self.length();
        if total.is_nan() || total <= 0.0 || !p.is_finite() {
            return None;
        }
        let at = self.nearest(p);
        if (self.at(at) - p).hypot() > reach {
            return None;
        }
        let k = (0..4)
            .filter(|k| !taken[*k])
            .min_by(|a, b| round_gap(s[*a], at, total).total_cmp(&round_gap(s[*b], at, total)))?;
        let mut out = s;
        out[k] = at;
        let gap = total * MIN_SIDE;
        let first = out[0];
        let rest = [out[1], out[2], out[3]].map(|x| (x - first).rem_euclid(total));
        let ends = [0.0, rest[0], rest[1], rest[2], total];
        let side = |j: usize| ends[j + 1] - ends[j];
        let in_order = (0..4).all(|j| side(j) > 0.0) && side(k) >= gap && side((k + 3) % 4) >= gap;
        // Kept as lengths increasing round from the first, as the corners
        // chosen on their own are.
        in_order.then(|| {
            (
                k,
                [first, first + rest[0], first + rest[1], first + rest[2]],
            )
        })
    }
}

fn round_gap(a: f64, b: f64, total: f64) -> f64 {
    let d = (a - b).rem_euclid(total);
    d.min(total - d)
}

/// The four lengths in order round from the first.
fn sort_round(four: &mut [f64; 4], total: f64) {
    let first = four[0];
    let mut rest = [four[1], four[2], four[3]].map(|x| (x - first).rem_euclid(total));
    rest.sort_by(f64::total_cmp);
    *four = [first, first + rest[0], first + rest[1], first + rest[2]];
}

/// The area the four points enclose, in that order (anticlockwise
/// positive).
fn quad_area(q: [Point; 4]) -> f64 {
    area(&q)
}

/// How far four points in order round the outline lie from the corners
/// of its box `boxed`, taken from whichever of them comes first.
fn box_distance(q: [Point; 4], boxed: &[Point; 4]) -> f64 {
    (0..4)
        .map(|r| {
            (0..4)
                .map(|k| (q[(k + r) % 4] - boxed[k]).hypot2())
                .sum::<f64>()
        })
        .fold(f64::INFINITY, f64::min)
}

/// Every way of making four corners: all of `fixed` (the sharp nodes,
/// four of them when there are more) and of `trials` as many as make up
/// four, each set given in order round the outline.
fn each_four(
    fixed: &[(f64, Point)],
    trials: &[(f64, Point)],
    f: &mut dyn FnMut([(f64, Point); 4]),
) {
    let mut ordered = |mut v: [(f64, Point); 4]| {
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        f(v);
    };
    if fixed.len() >= 4 {
        let n = fixed.len();
        for a in 0..n {
            for b in a + 1..n {
                for c in b + 1..n {
                    for d in c + 1..n {
                        ordered([fixed[a], fixed[b], fixed[c], fixed[d]]);
                    }
                }
            }
        }
        return;
    }
    let mut pick: Vec<(f64, Point)> = fixed.to_vec();
    fn walk(
        from: usize,
        trials: &[(f64, Point)],
        pick: &mut Vec<(f64, Point)>,
        f: &mut dyn FnMut([(f64, Point); 4]),
    ) {
        if pick.len() == 4 {
            f([pick[0], pick[1], pick[2], pick[3]]);
            return;
        }
        for k in from..trials.len() {
            pick.push(trials[k]);
            walk(k + 1, trials, pick, f);
            pick.pop();
        }
    }
    walk(0, trials, &mut pick, &mut ordered);
}

/// How much more each side between the corners `four` (in order round the
/// outline) bends than the side across, by `bend` (from, to).
fn uneven(four: [f64; 4], bend: &dyn Fn(f64, f64) -> f64) -> f64 {
    let b = [0, 1, 2, 3].map(|k| bend(four[k], four[(k + 1) % 4]));
    (b[0] - b[2]).abs() + (b[1] - b[3]).abs()
}

/// Of every four [`each_four`] makes, the one enclosing the most, less
/// [`UNEVEN_COST`] for how much more a side bends than the one across; of
/// those scoring about as well (within 1%, as round an ellipse), the one
/// nearest the corners of the box `boxed`. Empty when none encloses
/// anything.
fn pick_four(
    fixed: &[(f64, Point)],
    trials: &[(f64, Point)],
    boxed: &[Point; 4],
    bend: &dyn Fn(f64, f64) -> f64,
) -> Vec<f64> {
    let mut most = 0.0f64;
    each_four(fixed, trials, &mut |v| {
        most = most.max(quad_area(v.map(|x| x.1)));
    });
    if most <= 0.0 || !most.is_finite() {
        return Vec::new();
    }
    // Each four enclosing enough, with its score and its box distance.
    let mut weighed: Vec<(f64, f64, [f64; 4])> = Vec::new();
    each_four(fixed, trials, &mut |v| {
        let q = v.map(|x| x.1);
        let a = quad_area(q) / most;
        if a >= UNEVEN_FLOOR {
            let s = v.map(|x| x.0);
            weighed.push((a - UNEVEN_COST * uneven(s, bend), box_distance(q, boxed), s));
        }
    });
    let top = weighed
        .iter()
        .map(|w| w.0)
        .fold(f64::NEG_INFINITY, f64::max);
    weighed
        .iter()
        .filter(|w| w.0 >= top - 0.01)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|w| w.2.to_vec())
        .unwrap_or_default()
}

/// The four turned round so the first is the one from which the side to
/// the next runs most nearly to the right (`total`: the outline's length).
fn upright(four: [f64; 4], total: f64, at: impl Fn(f64) -> Point) -> [f64; 4] {
    let p = four.map(&at);
    let mut best = (f64::INFINITY, 0usize);
    for r in 0..4 {
        let d: Vec2 = p[(r + 1) % 4] - p[r];
        let angle = d.y.atan2(d.x).abs();
        if d.hypot() > 1e-12 && angle < best.0 - 1e-9 {
            best = (angle, r);
        }
    }
    let r = best.1;
    let mut out = [
        four[r],
        four[(r + 1) % 4],
        four[(r + 2) % 4],
        four[(r + 3) % 4],
    ];
    // Kept increasing round the loop from the first.
    for k in 1..4 {
        if out[k] < out[k - 1] {
            out[k] += total;
        }
    }
    out
}

/// The four lengths moved a little each, one at a time, while that makes
/// them enclose more: a corner found among points tried at a spacing
/// settles where the outline is roundest (the middle of a rounded
/// corner). `keep[k]`: corner k is a sharp node and stays.
fn settle(four: &mut [f64; 4], keep: [bool; 4], total: f64, at: impl Fn(f64) -> Point) {
    let mut step = total / TRIAL_POINTS as f64 / 2.0;
    while step > total * 1e-5 {
        let mut moved = false;
        for k in 0..4 {
            if keep[k] {
                continue;
            }
            for dir in [-1.0, 1.0] {
                let mut t = *four;
                t[k] += dir * step;
                let p = t.map(&at);
                let q = four.map(&at);
                // Stay between the neighbours round the loop.
                let (prev, next) = (four[(k + 3) % 4], four[(k + 1) % 4]);
                let inside =
                    round_gap(t[k], prev, total) > step && round_gap(t[k], next, total) > step;
                if inside && quad_area(p) > quad_area(q) + 1e-12 {
                    *four = t;
                    moved = true;
                }
            }
        }
        if !moved {
            step /= 2.0;
        }
    }
}

/// The polygon's area (anticlockwise positive).
fn area(pts: &[Point]) -> f64 {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f64>()
        / 2.0
}

/// The closed parts of `path` as polylines with a point every `step` or
/// closer, and where each part's nodes fall among its points.
fn parts(path: &BezPath, step: f64) -> Vec<(Vec<Point>, Vec<usize>)> {
    let mut out = Vec::new();
    let mut pts: Vec<Point> = Vec::new();
    let mut nodes: Vec<usize> = Vec::new();
    let (mut start, mut last) = (Point::ZERO, Point::ZERO);
    let push = |pts: &mut Vec<Point>, p: Point| {
        if pts.last().is_none_or(|q| (*q - p).hypot() > 1e-12) {
            pts.push(p);
        }
    };
    let seg = |pts: &mut Vec<Point>, nodes: &mut Vec<usize>, c: kurbo::CubicBez| {
        nodes.push(pts.len());
        let rough = (c.p1 - c.p0).hypot() + (c.p2 - c.p1).hypot() + (c.p3 - c.p2).hypot();
        let k = ((rough / step).ceil() as usize).clamp(1, 512);
        for j in 0..k {
            push(pts, c.eval(j as f64 / k as f64));
        }
    };
    let mut finish = |pts: &mut Vec<Point>, nodes: &mut Vec<usize>, closed: bool| {
        if closed && pts.len() >= 3 {
            // The last point back on the first is the same point.
            if pts.len() > 1 && (pts[pts.len() - 1] - pts[0]).hypot() < 1e-12 {
                pts.pop();
            }
            let n = pts.len();
            let nodes: Vec<usize> = nodes.iter().map(|i| i % n.max(1)).collect();
            out.push((std::mem::take(pts), nodes));
        }
        pts.clear();
        nodes.clear();
    };
    let line =
        |a: Point, b: Point| kurbo::CubicBez::new(a, a.lerp(b, 1.0 / 3.0), a.lerp(b, 2.0 / 3.0), b);
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                let closed = !pts.is_empty() && (last - start).hypot() < 1e-9;
                finish(&mut pts, &mut nodes, closed);
                start = p;
                last = p;
            }
            PathEl::LineTo(p) => {
                if (p - last).hypot() > 1e-12 {
                    seg(&mut pts, &mut nodes, line(last, p));
                }
                last = p;
            }
            PathEl::QuadTo(c, p) => {
                seg(
                    &mut pts,
                    &mut nodes,
                    kurbo::QuadBez::new(last, c, p).raise(),
                );
                last = p;
            }
            PathEl::CurveTo(a, c, p) => {
                seg(&mut pts, &mut nodes, kurbo::CubicBez::new(last, a, c, p));
                last = p;
            }
            PathEl::ClosePath => {
                if (start - last).hypot() > 1e-12 {
                    seg(&mut pts, &mut nodes, line(last, start));
                }
                finish(&mut pts, &mut nodes, true);
                last = start;
            }
        }
    }
    let closed = !pts.is_empty() && (last - start).hypot() < 1e-9;
    finish(&mut pts, &mut nodes, closed);
    out
}

/// The Coons patch over the outline between four corners: the point of
/// the unit square `(u, v)` (0 to 1 across and up) on the cloth.
pub struct Patch {
    ring: Ring,
    /// The corners as lengths along the outline, increasing from the
    /// first (bottom-left, bottom-right, top-right, top-left).
    s: [f64; 4],
    /// The length of each side, from corner k to corner k + 1.
    len: [f64; 4],
    corner: [Point; 4],
}

impl Patch {
    pub fn new(ring: Ring, s: [f64; 4]) -> Patch {
        let total = ring.length();
        let mut len = [0.0; 4];
        for k in 0..4 {
            len[k] = (s[(k + 1) % 4] - s[k]).rem_euclid(total);
        }
        // Four corners at one point: the whole outline is the first side.
        if len.iter().all(|l| *l < 1e-12) {
            len[0] = total;
        }
        let corner = s.map(|x| ring.at(x));
        Patch {
            ring,
            s,
            len,
            corner,
        }
    }

    /// Where on side `k` the fraction `f` of its length lies.
    fn side(&self, k: usize, f: f64) -> Point {
        self.ring.at(self.s[k] + f.clamp(0.0, 1.0) * self.len[k])
    }

    pub fn corners(&self) -> [Point; 4] {
        self.corner
    }

    /// The same patch with its corners taken round by `by`: corner `k`
    /// becomes corner `k + by`, so side `k + by` becomes side `k`.
    pub fn turned(self, by: usize) -> Patch {
        let s = [0, 1, 2, 3].map(|k| self.s[(k + by) % 4]);
        Patch::new(self.ring, s)
    }

    /// The outline the patch lies over.
    pub fn ring(&self) -> &Ring {
        &self.ring
    }

    /// The length of each side along the outline: bottom, right, top,
    /// left.
    pub fn side_lengths(&self) -> [f64; 4] {
        self.len
    }

    /// The side the outline's point nearest `p` lies on, and where along
    /// it (0 to 1), measured the way the cloth runs: across, left to
    /// right, on the bottom (0) and top (2) sides; up, bottom to top, on
    /// the right (1) and left (3) ones.
    pub fn place(&self, p: Point) -> (usize, f64) {
        let total = self.ring.length();
        let s = self.ring.nearest(p);
        for k in 0..4 {
            if self.len[k] <= 1e-12 {
                continue;
            }
            let d = (s - self.s[k]).rem_euclid(total);
            if d <= self.len[k] + 1e-9 {
                let f = (d / self.len[k]).clamp(0.0, 1.0);
                return (k, if k >= 2 { 1.0 - f } else { f });
            }
        }
        (0, 0.0)
    }

    /// The point of the patch at `(u, v)` (0 to 1 across and up).
    pub fn at(&self, u: f64, v: f64) -> Point {
        let (u, v) = (u.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
        let bottom = self.side(0, u);
        let right = self.side(1, v);
        let top = self.side(2, 1.0 - u);
        let left = self.side(3, 1.0 - v);
        let [p0, p1, p2, p3] = self.corner;
        let sides = (1.0 - v) * bottom.to_vec2()
            + v * top.to_vec2()
            + (1.0 - u) * left.to_vec2()
            + u * right.to_vec2();
        let corners = (1.0 - u) * (1.0 - v) * p0.to_vec2()
            + u * (1.0 - v) * p1.to_vec2()
            + u * v * p2.to_vec2()
            + (1.0 - u) * v * p3.to_vec2();
        (sides - corners).to_point()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn poly(pts: &[(f64, f64)]) -> BezPath {
        let mut p = BezPath::new();
        for (i, q) in pts.iter().enumerate() {
            if i == 0 {
                p.move_to(*q);
            } else {
                p.line_to(*q);
            }
        }
        p.close_path();
        p
    }

    fn corners_of(path: &BezPath) -> [Point; 4] {
        let ring = Ring::new(path).expect("ring");
        let s = ring.auto_corners();
        s.map(|x| ring.at(x))
    }

    fn near(a: Point, b: (f64, f64)) -> bool {
        (a - Point::new(b.0, b.1)).hypot() < 0.05
    }

    /// A rectangle's corners are its own, the first bottom-left, also
    /// when it was drawn clockwise.
    /// A flag's outline drawn by hand from a rectangle: dozens of nodes,
    /// some a hair apart, each real corner made of a few nodes that turn a
    /// little each while the wobbles between close nodes turn sharply. The
    /// corners found are the flag's four, not two side by side at one
    /// corner (which squeezed the contents into it).
    #[test]
    fn a_hand_drawn_flag_finds_its_four_corners() {
        let svg = concat!(
            "M793.42,326.17 C793.41,326.17,793.39,326.17,793.38,326.17 ",
            "C782.49,326.18,771.27,326.22,760.6,328.87 ",
            "C749.73,329.54,738.69,330.03,727.51,330.39 ",
            "C654.67,343.47,574.24,356.89,495.78,372.95 ",
            "C491.23,375,486.56,376.49,481.76,377.72 ",
            "C474.2,379.66,469.13,379.99,462.55,382.85 ",
            "C457.76,383.98,452.83,384.44,448.04,385.58 L441.49,387.36 L435.85,388.34 ",
            "C430.74,389.65,430.1,389.99,424.11,389.6 L422.56,388.97 ",
            "C421.71,389.17,420.85,389.38,420,389.58 C422.45,285.48,422,184.74,418.44,83.75 ",
            "C504.77,85.22,593.71,80.23,682.38,68.52 ",
            "C692.26,65.68,701.66,64.01,711.92,64.36 ",
            "C712.91,64.21,713.91,64.06,714.91,63.91 C727.39,64.44,740.85,61.84,752.6,57.77 ",
            "C753.11,57.68,753.62,57.59,754.13,57.5 C765.41,54.34,776.53,50.54,787.97,47.98 ",
            "C794.08,46.61,800.43,46.65,806.63,45.74 ",
            "C813.36,44.75,820.01,43.26,826.75,42.28 ",
            "C827.85,42.11,828.98,42.31,830.11,42.42 ",
            "C830.12,42.42,830.13,42.41,830.14,42.41 C835.35,42.29,839.07,41,844.52,40.08 ",
            "C848.83,39.35,853.12,39.28,857.51,39.68 L867,38.74 ",
            "C867.48,38.69,867.96,38.84,868.32,39.16 C868.69,39.47,868.9,39.93,868.92,40.41 ",
            "L869.57,46.1 L869.08,49.03 C869.12,61.13,869.8,72.09,873.78,83.54 ",
            "L882.19,158.24 L881.33,170.04 C877.21,180.34,877.74,189.86,879.08,200.8 ",
            "L879.03,201.42 C879.17,204.42,879.59,207.43,879.37,210.42 ",
            "C878.92,216.62,877.82,222.76,877.02,228.92 L877.01,229.04 ",
            "C876.13,232.28,875.44,235.56,874.45,238.75 ",
            "C873.58,241.54,872.42,244.23,871.52,246.99 ",
            "C870.88,251.76,870.95,256.31,871.54,260.9 ",
            "C873.52,266.93,875.76,272.88,877.41,279.01 ",
            "C878.35,282.49,878.68,286.1,879.09,289.72 ",
            "C879.14,289.88,879.19,290.05,879.24,290.22 L879.7,302.78 ",
            "C879.76,304.29,879.94,307.65,878.66,309.24 ",
            "C877.37,310.84,874.16,311.27,872.32,311.51 ",
            "C863.98,315.66,857.58,316.45,848.24,317.42 ",
            "C843.03,318.6,837.73,319.68,832.34,320.66 ",
            "C819.82,325.82,806.85,326.85,793.42,326.17 Z",
        );
        let path = BezPath::from_svg(svg).expect("svg");
        let ring = Ring::new(&path).expect("ring");
        let found = ring.points(ring.auto_corners());
        let want = [(418.4, 83.8), (868.3, 39.2), (878.7, 309.2), (420.0, 389.6)];
        for (k, w) in want.iter().enumerate() {
            assert!(
                (found[k] - Point::new(w.0, w.1)).hypot() < 4.0,
                "corner {k}: {found:?}"
            );
        }
    }

    /// Corners put by hand on one spot, or one dragged onto another, keep
    /// a little of the outline between them: no side shrinks to nothing.
    #[test]
    fn corners_put_on_one_spot_keep_apart() {
        let ring = Ring::new(&poly(&[
            (0.0, 0.0),
            (100.0, 0.0),
            (100.0, 50.0),
            (0.0, 50.0),
        ]))
        .expect("ring");
        let total = ring.length();
        let p = Point::new(100.0, 0.0);
        let s = ring.corners_near(&[Point::new(0.0, 0.0), p, p, Point::new(0.0, 50.0)]);
        for k in 0..3 {
            assert!(s[k + 1] - s[k] >= total * MIN_SIDE - 1e-9, "{s:?}");
        }
        assert!(s[0] + total - s[3] >= total * MIN_SIDE - 1e-9, "{s:?}");
        let all = ring.corners_near(&[p; 4]);
        for k in 0..3 {
            assert!(all[k + 1] - all[k] >= total * MIN_SIDE - 1e-9, "{all:?}");
        }
    }
    #[test]
    fn a_rectangle_keeps_its_corners_upright() {
        for p in [
            poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 20.0), (0.0, 20.0)]),
            poly(&[(0.0, 0.0), (0.0, 20.0), (40.0, 20.0), (40.0, 0.0)]),
        ] {
            let c = corners_of(&p);
            assert!(near(c[0], (0.0, 0.0)) && near(c[1], (40.0, 0.0)), "{c:?}");
            assert!(near(c[2], (40.0, 20.0)) && near(c[3], (0.0, 20.0)), "{c:?}");
        }
    }

    /// A page turned 35 degrees: its own four corners, the first the one
    /// the bottom side leaves to the right from, so the contents turn
    /// with the page rather than lying across it.
    #[test]
    fn a_turned_page_keeps_its_own_corners() {
        let (c, s) = (35f64.to_radians().cos(), 35f64.to_radians().sin());
        let turn = |x: f64, y: f64| (x * c - y * s, x * s + y * c);
        let pts = [
            turn(0.0, 0.0),
            turn(30.0, 0.0),
            turn(30.0, 40.0),
            turn(0.0, 40.0),
        ];
        let k = corners_of(&poly(&pts));
        for (got, want) in k.iter().zip(pts) {
            assert!(near(*got, want), "{k:?} {pts:?}");
        }
    }

    /// A notch cut into a side (two more sharp nodes, and one more
    /// inside) is passed over: the corners are the page's four.
    #[test]
    fn a_notch_in_a_side_is_not_a_corner() {
        let p = poly(&[
            (0.0, 0.0),
            (18.0, 0.0),
            (20.0, 4.0),
            (22.0, 0.0),
            (40.0, 0.0),
            (40.0, 30.0),
            (0.0, 30.0),
        ]);
        let k = corners_of(&p);
        assert!(near(k[0], (0.0, 0.0)) && near(k[1], (40.0, 0.0)), "{k:?}");
        assert!(near(k[2], (40.0, 30.0)) && near(k[3], (0.0, 30.0)), "{k:?}");
    }

    /// A tall strip narrowing to a tip thirty mm wide (a tower's edge seen
    /// from below, drawn by a user): both ends of the tip are corners,
    /// though they lie closer together than a sharp node's reach, rather
    /// than a point halfway down a long side; and a corner put by hand can
    /// go right up to the tip's end.
    #[test]
    fn a_narrow_tip_keeps_a_corner_at_each_end() {
        let path = BezPath::from_svg(
            "M956.1306762695313,-1495.571811282218 L1114.2054119654822,-1495.571811282218 \
             C1050,-1169.790771484375 910,-575 960,-179.46432495117188 L930,-195 \
             C847.7705571588607,-662.9128711975593 910,-1125 956.1306762695313,-1495.571811282218 Z",
        )
        .expect("the strip");
        let ring = Ring::new(&path).expect("a ring");
        let got = ring.points(ring.auto_corners());
        let want = [
            Point::new(956.13, -1495.57),
            Point::new(1114.21, -1495.57),
            Point::new(960.0, -179.46),
            Point::new(930.0, -195.0),
        ];
        for (g, w) in got.iter().zip(want) {
            assert!((*g - w).hypot() < 1.0, "{got:?}");
        }
        let by_hand = ring.points(ring.corners_near(&want));
        for (g, w) in by_hand.iter().zip(want) {
            assert!((*g - w).hypot() < 1.0, "{by_hand:?}");
        }
    }

    /// A thin wedge (a box's lid seen from low down): two very sharp tips
    /// and two blunt corners, one of them rounded. The nodes beside a tip
    /// turn as sharply as it but are no corners of their own: the four
    /// corners lie apart, at the tips and the blunt corners.
    #[test]
    fn the_nodes_beside_a_sharp_tip_are_not_more_corners() {
        let mut pts: Vec<(f64, f64)> = Vec::new();
        // The front edge, from the left tip by the front corner to the
        // right tip, in fine steps.
        for k in 0..=20 {
            let t = k as f64 / 20.0;
            pts.push((322.0 + 49.0 * t, 203.0 - 16.0 * t));
        }
        for k in 1..=40 {
            let t = k as f64 / 40.0;
            pts.push((371.0 + 134.0 * t, 187.0 + 7.0 * t));
        }
        // The back edge, rounded in its middle, back to the left tip.
        for k in 1..60 {
            let t = k as f64 / 60.0;
            let x = 505.0 - 183.0 * t;
            let bulge = 14.0 * (t * std::f64::consts::PI).sin().powf(0.5);
            pts.push((x, 194.0 + 9.0 * t + bulge));
        }
        let path = poly(&pts);
        let ring = Ring::new(&path).expect("a ring");
        let s = ring.auto_corners();
        let total = ring.length();
        for k in 0..4 {
            assert!(
                round_gap(s[k], s[(k + 1) % 4], total) > total * 0.05,
                "{:?}",
                ring.points(s)
            );
        }
        let got = ring.points(s);
        for want in [(322.0, 203.0), (371.0, 187.0), (505.0, 194.0)] {
            assert!(got.iter().any(|p| near(*p, want)), "{got:?}");
        }
    }

    /// A box seen from one side and above, its front and its left side
    /// drawn as one outline (six sharp nodes, one where the two top edges
    /// meet turning inward): the corners are the box's four upright edges'
    /// ends, so the cloth wraps round it with a bend on the top and one on
    /// the bottom, not the bottom of the near edge, which encloses a little
    /// more.
    #[test]
    fn a_box_seen_from_a_side_wraps_round_it() {
        let box_outline = poly(&[
            (1877.0, 503.0),
            (1883.0, 268.0),
            (1966.0, 184.0),
            (2287.0, 250.0),
            (2300.0, 489.0),
            (1950.0, 466.0),
        ]);
        let k = corners_of(&box_outline);
        let want = [
            (1883.0, 268.0),
            (2287.0, 250.0),
            (2300.0, 489.0),
            (1877.0, 503.0),
        ];
        for (got, w) in k.iter().zip(want) {
            assert!(near(*got, w), "{k:?}");
        }
        // As drawn by hand, its corners rounded.
        let svg = concat!(
            "M1877.14,503.19 L1940.43,468.97 C1950.18,463.69,1961.27,461.37,1972.32,462.3 ",
            "L2300,489.66 L2287.87,250.17 C2287.72,247.14,2285.5,244.61,2282.52,244.06 ",
            "L1966.38,184.15 C1963.29,183.57,1960.11,184.62,1957.98,186.95 L1883.12,268.71 ",
            "L1873.94,501.19 C1873.91,501.97,1874.3,502.71,1874.96,503.12 ",
            "C1875.62,503.53,1876.46,503.56,1877.14,503.19 Z",
        );
        let k = corners_of(&BezPath::from_svg(svg).expect("svg"));
        let want = [
            (1883.1, 268.7),
            (2287.9, 250.2),
            (2300.0, 489.7),
            (1875.0, 503.1),
        ];
        for (got, w) in k.iter().zip(want) {
            assert!((*got - Point::new(w.0, w.1)).hypot() < 6.0, "{k:?}");
        }
    }

    /// A page with one rounded corner (three sharp nodes): those three
    /// stay corners and the fourth goes on the rounded one.
    #[test]
    fn three_sharp_corners_stay_and_the_round_one_is_found() {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((40.0, 0.0));
        p.line_to((40.0, 22.0));
        p.curve_to((40.0, 27.5), (35.5, 32.0), (30.0, 32.0));
        p.line_to((0.0, 32.0));
        p.close_path();
        let k = corners_of(&p);
        assert!(near(k[0], (0.0, 0.0)) && near(k[1], (40.0, 0.0)), "{k:?}");
        assert!(near(k[3], (0.0, 32.0)), "{k:?}");
        // On the rounded corner, about at its middle.
        assert!(k[2].x > 33.0 && k[2].y > 25.0, "{k:?}");
    }

    /// An outline of many hundreds of nodes (a traced shape) still makes
    /// a ring and finds its corners.
    #[test]
    fn an_outline_of_many_nodes_is_taken() {
        let mut pts = Vec::new();
        for i in 0..300 {
            pts.push((i as f64 * 0.1, (i as f64 * 0.7).sin() * 0.02));
        }
        pts.push((30.0, 20.0));
        pts.push((0.0, 20.0));
        let k = corners_of(&poly(&pts));
        assert!(near(k[0], (0.0, 0.0)), "{k:?}");
        assert!(near(k[2], (30.0, 20.0)), "{k:?}");
    }

    /// Corners put by hand go onto the outline, the first staying first.
    #[test]
    fn corners_by_hand_snap_onto_the_outline() {
        let ring =
            Ring::new(&poly(&[(0.0, 0.0), (40.0, 0.0), (40.0, 20.0), (0.0, 20.0)])).expect("ring");
        let s = ring.corners_near(&[
            Point::new(10.0, -3.0),
            Point::new(43.0, 10.0),
            Point::new(30.0, 25.0),
            Point::new(-2.0, 10.0),
        ]);
        let p = s.map(|x| ring.at(x));
        assert!(near(p[0], (10.0, 0.0)) && near(p[1], (40.0, 10.0)), "{p:?}");
        assert!(near(p[2], (30.0, 20.0)) && near(p[3], (0.0, 10.0)), "{p:?}");
    }

    /// A rounded square turned 30 degrees (no sharp node at all, like a
    /// phone's screen drawn askew): the corners settle on the middle of
    /// its four round corners and turn with it, not on the points nearest
    /// the corners of its box, which lie along its sides.
    #[test]
    fn a_turned_rounded_rectangle_finds_its_round_corners() {
        let r = crate::geometry::RoundedRect::new(0.0, 0.0, 40.0, 40.0, 6.0);
        let turn = crate::geometry::Affine::rotate(30f64.to_radians());
        let path = turn * crate::geometry::Shape::to_path(&r, 1e-6);
        let k = corners_of(&path);
        // The middle of the round corner at (0, 0): 6 - 6 / sqrt 2 in from
        // each side.
        let inset = 6.0 - 6.0 / 2f64.sqrt();
        let want = [
            (inset, inset),
            (40.0 - inset, inset),
            (40.0 - inset, 40.0 - inset),
            (inset, 40.0 - inset),
        ]
        .map(|(x, y)| turn * Point::new(x, y));
        for (got, w) in k.iter().zip(want) {
            assert!((*got - w).hypot() < 0.3, "{k:?} {want:?}");
        }
    }

    /// An ellipse (no corner anywhere, every four round it of the same
    /// make): the corners face the corners of its box, so the contents
    /// stand upright on it, not on one corner.
    #[test]
    fn an_ellipse_takes_the_corners_facing_its_box() {
        let e = crate::geometry::Ellipse::new(Point::new(20.0, 10.0), (20.0, 10.0), 0.0);
        let k = corners_of(&crate::geometry::Shape::to_path(&e, 1e-6));
        let (c, s) = (45f64.to_radians().cos(), 45f64.to_radians().sin());
        let want = [(-c, -s), (c, -s), (c, s), (-c, s)]
            .map(|(x, y)| Point::new(20.0 + 20.0 * x, 10.0 + 10.0 * y));
        for (got, w) in k.iter().zip(want) {
            assert!((*got - w).hypot() < 1.5, "{k:?} {want:?}");
        }
    }
}
