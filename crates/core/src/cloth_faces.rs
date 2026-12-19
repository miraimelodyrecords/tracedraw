//! Faces of a cloth between creases drawn on it, as the sides of a box
//! seen from a corner.
//!
//! A crease is a line drawn by hand, straight or curved. It ends on the
//! outline or on another crease: an end that stops a little short of
//! either, or runs a little past, is taken to meet it, and what runs past
//! is dropped. An end left inside the cloth meets what is nearest it from
//! further off still, as a crease drawn up from a shirt's armpit that
//! stops a little above it: such an end would split nothing. So a crease
//! can stop halfway across the cloth, where it meets another one, as the
//! upright edge of a box stops at the edge of its lid. The outline and the creases split the cloth into faces; each
//! face finds its own four corners, as the whole cloth does (see
//! [`crate::cloth_outline::Ring::auto_corners`]), and is a Coons patch of
//! its own. A corner of the cloth put by hand moves the nearest corner of
//! the face whose edge it lies on, so long as that face's corners still
//! go round it in order; the other faces keep theirs.
//!
//! The faces are then opened out flat, as a cardboard box is opened into
//! its net: the largest face lies as it is, and each other one is laid
//! next to a face already laid, along the crease they share, turned and
//! sized so that the crease is the same length and lies at the same place
//! on both. The contents are spread over that net, so a page laid over
//! the cloth runs on from one face to the next across every crease, each
//! face taking the share of the page its size gives it.
//!
//! A crease that meets nothing at one of its ends splits no face and is
//! passed over.
//!
//! Faces can be named by hand as the sides of a box (see [`FaceName`]).
//! With two named or more, each named face is turned as it stands on the
//! box (the lid's edge against the front is its bottom one, its edge
//! against the right side its right one), and a sticker folds from its own
//! face onto every face beside it, each turned as on the box: from the
//! side onto the lid as well as from the front. Faces with no name, and
//! cloths with fewer than two, are laid as before.

use crate::cloth_outline::{Patch, Ring};
use crate::geometry::{BezPath, Point, Vec2};
use serde::{Deserialize, Serialize};

/// Which side of a box a face of a cloth is, named by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaceName {
    Front,
    Back,
    Top,
    Bottom,
    Left,
    Right,
}

impl FaceName {
    pub const ALL: [FaceName; 6] = [
        FaceName::Front,
        FaceName::Back,
        FaceName::Top,
        FaceName::Bottom,
        FaceName::Left,
        FaceName::Right,
    ];

    /// The way the face looks out of the box, then its right and its up,
    /// as the box stands: x to the right, y up, z toward who looks at it.
    /// The lid's up runs away from the front; the bottom's toward it.
    fn axes(self) -> [[i8; 3]; 3] {
        match self {
            FaceName::Front => [[0, 0, 1], [1, 0, 0], [0, 1, 0]],
            FaceName::Back => [[0, 0, -1], [-1, 0, 0], [0, 1, 0]],
            FaceName::Right => [[1, 0, 0], [0, 0, -1], [0, 1, 0]],
            FaceName::Left => [[-1, 0, 0], [0, 0, 1], [0, 1, 0]],
            FaceName::Top => [[0, 1, 0], [1, 0, 0], [0, 0, -1]],
            FaceName::Bottom => [[0, -1, 0], [1, 0, 0], [0, 0, 1]],
        }
    }

    /// The side of this face's flat box (0 bottom, 1 right, 2 top, 3
    /// left) along which it meets face `other` on a box; none for a face
    /// it does not meet (itself, or the one across from it).
    pub fn side_toward(self, other: FaceName) -> Option<usize> {
        let [_, right, up] = self.axes();
        let [out, _, _] = other.axes();
        let dot = |a: [i8; 3], b: [i8; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        match (dot(out, right), dot(out, up)) {
            (0, 1) => Some(2),
            (0, -1) => Some(0),
            (1, 0) => Some(1),
            (-1, 0) => Some(3),
            _ => None,
        }
    }
}

/// How near the outline or another crease a crease's end must come to
/// meet it, as a share of the diagonal of the outline's box.
pub const REACH: f64 = 0.04;

/// How near the outline or another crease the end of a crease stopping
/// inside the cloth must come to meet it, as a share of the diagonal of
/// the outline's box: an end left loose there would split nothing.
pub const INNER_REACH: f64 = 0.10;

/// How near a face's edge a corner put by hand must lie to move one of
/// that face's corners, as a share of the diagonal of the outline's box.
const ON_EDGE: f64 = 0.005;

/// Points closer together than this share of the diagonal are one.
const SAME: f64 = 1e-7;

/// Faces smaller than this share of the cloth's area are left out: slivers
/// left between creases drawn nearly on top of each other.
const LEAST_FACE: f64 = 0.002;

/// A turn, a scaling and a move of the plane: z to s z + t, as complex
/// numbers.
#[derive(Debug, Clone, Copy)]
struct Sim {
    s: Vec2,
    t: Vec2,
}

fn cmul(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x)
}

fn cdiv(a: Vec2, b: Vec2) -> Option<Vec2> {
    let d = b.hypot2();
    (d.is_finite() && d > 1e-24)
        .then(|| Vec2::new((a.x * b.x + a.y * b.y) / d, (a.y * b.x - a.x * b.y) / d))
}

impl Sim {
    const SAME_PLACE: Sim = Sim {
        s: Vec2::new(1.0, 0.0),
        t: Vec2::ZERO,
    };

    fn apply(&self, z: Vec2) -> Vec2 {
        cmul(self.s, z) + self.t
    }

    fn undo(&self, z: Vec2) -> Option<Vec2> {
        cdiv(z - self.t, self.s)
    }

    /// The one taking `a1` to `b1` and `a2` to `b2`.
    fn through(a1: Vec2, a2: Vec2, b1: Vec2, b2: Vec2) -> Option<Sim> {
        let s = cdiv(b2 - b1, a2 - a1)?;
        (s.x.is_finite() && s.y.is_finite()).then(|| Sim {
            s,
            t: b1 - cmul(s, a1),
        })
    }
}

/// One face: its patch, how wide and tall it is along it, and where its
/// own flat box (0 to `w` across, 0 to `h` up) lies in the net.
struct Face {
    /// Its outline, anticlockwise.
    outline: Vec<Point>,
    patch: Patch,
    w: f64,
    h: f64,
    net: Sim,
}

impl Face {
    /// The face of outline `pts` with `patch` over it, the size of its flat
    /// box the mean of its opposite sides; None for one with no size.
    fn over(pts: &[Point], patch: Patch) -> Option<Face> {
        let [b, r, t, l] = patch.side_lengths();
        let (w, h) = ((b + t) / 2.0, (l + r) / 2.0);
        (w.is_finite() && h.is_finite() && w > 1e-9 && h > 1e-9).then(|| Face {
            outline: pts.to_vec(),
            patch,
            w,
            h,
            net: Sim::SAME_PLACE,
        })
    }

    /// The point of the face at `l` on its flat box; off the box, the
    /// face carried on past its edge as it runs there (a quarter of its
    /// size at most), so what lies just past the edge stays next to it.
    fn extended(&self, l: Vec2) -> Point {
        let (w, h) = (self.w, self.h);
        let l = Vec2::new(
            l.x.clamp(-0.25 * w, 1.25 * w),
            l.y.clamp(-0.25 * h, 1.25 * h),
        );
        let c = Vec2::new(l.x.clamp(0.0, w), l.y.clamp(0.0, h));
        let (u, v) = (c.x / w, c.y / h);
        let q = self.patch.at(u, v);
        let off = l - c;
        if off.hypot2() == 0.0 {
            return q;
        }
        let e = 1e-3;
        let (u0, u1) = ((u - e).max(0.0), (u + e).min(1.0));
        let (v0, v1) = ((v - e).max(0.0), (v + e).min(1.0));
        let du = (self.patch.at(u1, v) - self.patch.at(u0, v)) / ((u1 - u0) * w);
        let dv = (self.patch.at(u, v1) - self.patch.at(u, v0)) / ((v1 - v0) * h);
        q + du * off.x + dv * off.y
    }

    /// Where point `p` of the face's outline lies on its flat box.
    fn flat(&self, p: Point) -> Vec2 {
        let (k, c) = self.patch.place(p);
        match k {
            0 => Vec2::new(c * self.w, 0.0),
            1 => Vec2::new(self.w, c * self.h),
            2 => Vec2::new(c * self.w, self.h),
            _ => Vec2::new(0.0, c * self.h),
        }
    }

    /// The face with its corners taken round by `by` (see
    /// [`Patch::turned`]); none when it has no width or height.
    fn turned(self, by: usize) -> Option<Face> {
        let patch = self.patch.turned(by);
        let [b, r, t, l] = patch.side_lengths();
        let (w, h) = ((b + t) / 2.0, (l + r) / 2.0);
        (w.is_finite() && h.is_finite() && w > 1e-9 && h > 1e-9).then_some(Face {
            outline: self.outline,
            patch,
            w,
            h,
            net: self.net,
        })
    }
}

/// A cloth's faces between the creases drawn on it, opened out flat.
pub struct Faces {
    /// In the order they were laid in the net, the largest first.
    faces: Vec<Face>,
    /// The net's box.
    origin: Vec2,
    size: Vec2,
    /// Which of the creases given split the cloth.
    kept: Vec<bool>,
    /// The net opened out from each face in turn (see [`Faces::at_from`]):
    /// for each face laid first, where every face's flat box lies, the
    /// face laid first staying where the net puts it.
    rooted: Vec<Vec<Option<Sim>>>,
    /// Whether the net is folded over itself (see [`Faces::tangled`]).
    tangled: bool,
    /// Each face's name given by hand, if any.
    names: Vec<Option<FaceName>>,
    /// Whether two faces or more are named (see [`unfold`]).
    named: bool,
    /// The faces next to each other, as laid.
    links: Vec<Link>,
    /// The faces next to each other.
    next_to: Vec<(usize, usize)>,
}

/// Faces next to each other on the cloth: the two, the ends of the crease
/// they share and how long it is.
type Link = (usize, usize, Point, Point, f64);

/// The faces opened out flat for one sticker (see [`Faces::sticker_net`]):
/// where each face's flat box lies.
#[derive(Debug, Clone)]
pub struct Net {
    at: Vec<Option<Sim>>,
}

impl Net {
    /// A number for the net, to tell pictures bent on it from those bent
    /// on another.
    pub fn key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for s in &self.at {
            match s {
                Some(s) => [s.s.x, s.s.y, s.t.x, s.t.y].map(f64::to_bits).hash(&mut h),
                None => 0u8.hash(&mut h),
            }
        }
        h.finish()
    }
}

/// How sharply a face's outline must turn where creases meet (the outline
/// or one another) for the meeting to be a corner of the face (degrees):
/// a box's lid seen from low down turns little at the corner over an
/// upright edge, a crease running on straight past another's end not at
/// all.
const KNOWN_CORNER_DEGREES: f64 = 8.0;
/// How far either side of a meeting of creases, as a share of the face's
/// outline, the way it turns there is measured.
const KNOWN_CORNER_REACH: f64 = 0.02;
/// How far from its face's outline, as a part of the cloth's diagonal, a
/// corner put by hand may lie and still count (further, the creases have
/// moved away from it).
const HAND_CORNER_REACH: f64 = 0.02;

/// Creases nearer a sticker's middle than one another by less than this
/// share of the sticker's diagonal are as near (see [`unfold`]).
const NEAR_TIE: f64 = 0.05;

/// The faces opened out flat from face `root`, left where `start` puts it,
/// as a sticker on it folds: every face next to `root` laid against it,
/// then the faces next to those, and so on; among faces as far from
/// `root`, the one sharing the longest crease first, upright ones first.
/// A face laid upright, as it stands on the cloth, comes before one laid
/// turned, however far: round a box's corner the lid is laid against the
/// front, upright, rather than turned against the side (a figure on the
/// corner had its head turned on the lid). With the faces `named` as a
/// box's sides, each turned as on the box, the nearer face always comes
/// first: from the side the lid is laid against the side, turned as it
/// is on the box, and a sticker there folds straight onto it.
/// With `near` (how far a sticker's middle is from each link's crease, and
/// how much nearer counts), the faces across the creases nearest it are
/// laid first: it folds over the edges it is seen beside. Of creases as
/// near (round a corner it is seen on), upright ones first, as unnamed.
/// Where each face's flat box lies; none for a face no crease joins to
/// the others.
fn unfold(
    faces: &[Face],
    links: &[Link],
    root: usize,
    start: Sim,
    named: bool,
    near: Option<(&[f64], f64)>,
) -> Vec<Option<Sim>> {
    let mut at: Vec<Option<Sim>> = vec![None; faces.len()];
    let mut depth = vec![usize::MAX; faces.len()];
    if root >= faces.len() {
        return at;
    }
    at[root] = Some(start);
    depth[root] = 0;
    loop {
        let mut next: Option<(f64, bool, usize, f64, usize, usize, Sim)> = None;
        for (i, &(f, g, p, q, len)) in links.iter().enumerate() {
            let (laid, new) = match (at[f].is_some(), at[g].is_some()) {
                (true, false) => (f, g),
                (false, true) => (g, f),
                _ => continue,
            };
            let Some(sim) = at[laid] else { continue };
            let (a, b) = (&faces[laid], &faces[new]);
            let (ap, aq) = (sim.apply(a.flat(p)), sim.apply(a.flat(q)));
            if let Some(s) = Sim::through(b.flat(p), b.flat(q), ap, aq) {
                let upright = s.s.x / s.s.hypot().max(1e-12);
                let score = len * (0.5 + 0.5 * upright);
                let d = depth[laid];
                let up = upright > UPRIGHT;
                let c = near.and_then(|(x, _)| x.get(i)).copied().unwrap_or(0.0);
                let tie = near.map_or(0.0, |(_, t)| t);
                let better = next.as_ref().is_none_or(|(nc, nup, nd, ns, ..)| {
                    if (c - *nc).abs() > tie.max(1e-9) {
                        return c < *nc;
                    }
                    if named && near.is_none() {
                        d < *nd || (d == *nd && ((up && !*nup) || (up == *nup && score > *ns)))
                    } else {
                        (up && !*nup) || (up == *nup && (d < *nd || (d == *nd && score > *ns)))
                    }
                });
                if better {
                    next = Some((c, up, d, score, laid, new, s));
                }
            }
        }
        let Some((_, _, d, _, _, new, sim)) = next else {
            break;
        };
        at[new] = Some(sim);
        depth[new] = d + 1;
    }
    at
}

/// How near upright a face must be laid to count as upright: the cosine
/// of its turn in the net (under 45 degrees).
const UPRIGHT: f64 = std::f64::consts::FRAC_1_SQRT_2;

/// A line of the arrangement: the outline (closed) or a crease.
struct Line {
    pts: Vec<Point>,
    closed: bool,
}

impl Line {
    fn segments(&self) -> usize {
        if self.closed {
            self.pts.len()
        } else {
            self.pts.len().saturating_sub(1)
        }
    }

    fn segment(&self, j: usize) -> (Point, Point) {
        (self.pts[j], self.pts[(j + 1) % self.pts.len()])
    }
}

/// Where segments `a`-`b` and `c`-`d` cross: how far along each (0 to 1).
fn crossing(a: Point, b: Point, c: Point, d: Point) -> Option<(f64, f64)> {
    let r = b - a;
    let s = d - c;
    let den = r.cross(s);
    if !den.is_finite() || den.abs() < 1e-18 {
        return None;
    }
    let ac = c - a;
    let t = ac.cross(s) / den;
    let u = ac.cross(r) / den;
    let e = 1e-9;
    (t >= -e && t <= 1.0 + e && u >= -e && u <= 1.0 + e)
        .then(|| (t.clamp(0.0, 1.0), u.clamp(0.0, 1.0)))
}

/// The point of segment `a`-`b` nearest `p`.
fn nearest_on(a: Point, b: Point, p: Point) -> Point {
    let d = b - a;
    let l = d.hypot2();
    if l < 1e-24 {
        return a;
    }
    let t = ((p - a).dot(d) / l).clamp(0.0, 1.0);
    a + d * t
}

/// Nodes made one when they lie closer than a given distance.
struct Nodes {
    pts: Vec<Point>,
    parent: Vec<usize>,
    cells: std::collections::HashMap<(i64, i64), Vec<usize>>,
    cell: f64,
}

impl Nodes {
    fn new(cell: f64) -> Nodes {
        Nodes {
            pts: Vec::new(),
            parent: Vec::new(),
            cells: std::collections::HashMap::new(),
            cell,
        }
    }

    fn key(&self, p: Point) -> (i64, i64) {
        (
            (p.x / self.cell).floor() as i64,
            (p.y / self.cell).floor() as i64,
        )
    }

    /// A node at `p`: one already there, or a new one.
    fn at(&mut self, p: Point) -> usize {
        let (kx, ky) = self.key(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(list) = self.cells.get(&(kx + dx, ky + dy)) {
                    if let Some(&n) = list
                        .iter()
                        .find(|&&n| (self.pts[n] - p).hypot() <= self.cell)
                    {
                        return n;
                    }
                }
            }
        }
        let n = self.pts.len();
        self.pts.push(p);
        self.parent.push(n);
        self.cells.entry((kx, ky)).or_default().push(n);
        n
    }
}

/// The closed polyline `pts` as a path.
fn polygon(pts: &[Point]) -> BezPath {
    let mut path = BezPath::new();
    for (i, p) in pts.iter().enumerate() {
        if i == 0 {
            path.move_to(*p);
        } else {
            path.line_to(*p);
        }
    }
    path.close_path();
    path
}

/// Whether `p` lies inside polygon `poly`.
fn inside(poly: &[Point], p: Point) -> bool {
    let mut is = false;
    let mut j = poly.len().wrapping_sub(1);
    for (i, a) in poly.iter().enumerate() {
        let b = poly[j % poly.len()];
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            is = !is;
        }
        j = i;
    }
    is
}

/// The middle of the area inside `pts` (the average of its points when it
/// has none).
fn centroid(pts: &[Point]) -> Point {
    let n = pts.len();
    let (mut a, mut x, mut y) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let (p, q) = (pts[i], pts[(i + 1) % n]);
        let c = p.x * q.y - q.x * p.y;
        a += c;
        x += (p.x + q.x) * c;
        y += (p.y + q.y) * c;
    }
    if a.abs() > 1e-12 {
        return Point::new(x / (3.0 * a), y / (3.0 * a));
    }
    let k = n.max(1) as f64;
    Point::new(
        pts.iter().map(|p| p.x).sum::<f64>() / k,
        pts.iter().map(|p| p.y).sum::<f64>() / k,
    )
}

fn signed_area(pts: &[Point]) -> f64 {
    let n = pts.len();
    (0..n)
        .map(|i| pts[i].to_vec2().cross(pts[(i + 1) % n].to_vec2()))
        .sum::<f64>()
        / 2.0
}

/// The area two convex anticlockwise polygons cover both.
fn overlap(a: &[Point], b: &[Point]) -> f64 {
    let mut out: Vec<Point> = a.to_vec();
    for i in 0..b.len() {
        let (p, q) = (b[i], b[(i + 1) % b.len()]);
        let inside = |x: Point| (q - p).cross(x - p) >= 0.0;
        let input = std::mem::take(&mut out);
        for j in 0..input.len() {
            let (s, e) = (input[j], input[(j + 1) % input.len()]);
            let cut = |s: Point, e: Point| {
                let (ds, de) = ((q - p).cross(s - p), (q - p).cross(e - p));
                let t = ds / (ds - de);
                if t.is_finite() {
                    s.lerp(e, t)
                } else {
                    s
                }
            };
            match (inside(s), inside(e)) {
                (true, true) => out.push(e),
                (true, false) => out.push(cut(s, e)),
                (false, true) => {
                    out.push(cut(s, e));
                    out.push(e);
                }
                (false, false) => {}
            }
        }
        if out.len() < 3 {
            return 0.0;
        }
    }
    signed_area(&out).max(0.0)
}

/// How much of the smaller of two faces may lie under the other in the net
/// before the net counts as folded over itself: the edges faces share
/// are not met exactly.
const MOST_OVERLAP: f64 = 0.03;

impl Faces {
    /// The faces of the cloth inside `outline` (anticlockwise, y up)
    /// between `creases` (each a line of points on the page). None when no
    /// crease splits the cloth.
    pub fn new(outline: &Ring, creases: &[Vec<Point>]) -> Option<Faces> {
        Faces::with_corners(outline, creases, &[])
    }

    /// As [`Faces::new`], with the cloth's corners put by hand (on the
    /// page, on the outline; none: each face chooses its own).
    pub fn with_corners(
        outline: &Ring,
        creases: &[Vec<Point>],
        by_hand: &[Point],
    ) -> Option<Faces> {
        Faces::named(outline, creases, by_hand, &[], &[])
    }

    /// As [`Faces::with_corners`], with faces named by hand: each name
    /// given with a point of the face it names (on the page). A point in
    /// no face names none; of two in one face, the last counts. `fixed`
    /// gives faces their four corners by hand, each with a point of the
    /// face (on the page), the same way: a face given them keeps them,
    /// moved onto its outline, while they still lie on it.
    pub fn named(
        outline: &Ring,
        creases: &[Vec<Point>],
        by_hand: &[Point],
        names: &[(Point, FaceName)],
        fixed: &[(Point, [Point; 4])],
    ) -> Option<Faces> {
        let ring = outline.polyline();
        if ring.len() < 3 || creases.is_empty() {
            return None;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in ring {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
        }
        let diag = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt();
        if !diag.is_finite() || diag < 1e-9 {
            return None;
        }
        let whole = signed_area(ring).abs();

        // The lines: the outline first, then each crease of two points or
        // more, its ends taken onto what they come near.
        let mut lines = vec![Line {
            pts: ring.to_vec(),
            closed: true,
        }];
        let mut crease_line: Vec<Option<usize>> = Vec::with_capacity(creases.len());
        for c in creases {
            let mut pts: Vec<Point> = c
                .iter()
                .copied()
                .filter(|p| p.x.is_finite() && p.y.is_finite())
                .collect();
            pts.dedup_by(|a, b| (*a - *b).hypot() < diag * 1e-9);
            if pts.len() >= 2 {
                crease_line.push(Some(lines.len()));
                lines.push(Line { pts, closed: false });
            } else {
                crease_line.push(None);
            }
        }
        if lines.len() < 2 {
            return None;
        }
        let reach = REACH * diag;
        let inner_reach = INNER_REACH * diag;
        for i in 1..lines.len() {
            for end in [0, 1] {
                let p = if end == 0 {
                    lines[i].pts[0]
                } else {
                    lines[i].pts[lines[i].pts.len() - 1]
                };
                let mut best: Option<(f64, Point)> = None;
                for (k, other) in lines.iter().enumerate() {
                    if k == i {
                        continue;
                    }
                    for j in 0..other.segments() {
                        let (a, b) = other.segment(j);
                        let q = nearest_on(a, b, p);
                        let d = (q - p).hypot();
                        if best.is_none_or(|(bd, _)| d < bd) {
                            best = Some((d, q));
                        }
                    }
                }
                if let Some((d, q)) = best {
                    if d <= reach || (d <= inner_reach && inside(ring, p)) {
                        let pts = &mut lines[i].pts;
                        if end == 0 {
                            pts[0] = q;
                        } else {
                            let n = pts.len();
                            pts[n - 1] = q;
                        }
                    }
                }
            }
        }

        // Nodes where the lines cross, and at their points.
        let mut nodes = Nodes::new(SAME * diag);
        let mut splits: Vec<Vec<Vec<(f64, usize)>>> = lines
            .iter()
            .map(|l| vec![Vec::new(); l.segments()])
            .collect();
        let boxes: Vec<Vec<(f64, f64, f64, f64)>> = lines
            .iter()
            .map(|l| {
                (0..l.segments())
                    .map(|j| {
                        let (a, b) = l.segment(j);
                        (a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
                    })
                    .collect()
            })
            .collect();
        let slack = diag * 1e-9;
        for i in 1..lines.len() {
            for k in 0..lines.len() {
                if k == i || (k > 0 && k < i) {
                    continue;
                }
                for j in 0..lines[i].segments() {
                    let bi = boxes[i][j];
                    for l in 0..lines[k].segments() {
                        let bk = boxes[k][l];
                        if bi.2 + slack < bk.0
                            || bk.2 + slack < bi.0
                            || bi.3 + slack < bk.1
                            || bk.3 + slack < bi.1
                        {
                            continue;
                        }
                        let (a, b) = lines[i].segment(j);
                        let (c, d) = lines[k].segment(l);
                        if let Some((t, u)) = crossing(a, b, c, d) {
                            let n = nodes.at(a + (b - a) * t);
                            splits[i][j].push((t, n));
                            splits[k][l].push((u, n));
                        }
                    }
                }
            }
        }

        // The edges between nodes, each once, and the line it came from.
        let mut edges: Vec<(usize, usize, usize)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (i, line) in lines.iter().enumerate() {
            for (j, split) in splits[i].iter_mut().enumerate() {
                let (a, b) = line.segment(j);
                let mut chain = vec![nodes.at(a)];
                let mut mid = std::mem::take(split);
                mid.sort_by(|x, y| x.0.total_cmp(&y.0));
                chain.extend(mid.into_iter().map(|(_, n)| n));
                chain.push(nodes.at(b));
                for w in chain.windows(2) {
                    let (p, q) = (w[0], w[1]);
                    if p != q && seen.insert((p.min(q), p.max(q))) {
                        edges.push((p, q, i));
                    }
                }
            }
        }

        // Edges with a loose end split nothing: drop them, and those left
        // loose by that, and so on.
        let n = nodes.pts.len();
        let mut alive = vec![true; edges.len()];
        let mut touching: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (e, &(p, q, _)) in edges.iter().enumerate() {
            touching[p].push(e);
            touching[q].push(e);
        }
        let mut degree: Vec<usize> = touching.iter().map(|t| t.len()).collect();
        let mut loose: Vec<usize> = (0..n).filter(|&v| degree[v] == 1).collect();
        while let Some(v) = loose.pop() {
            if degree[v] != 1 {
                continue;
            }
            let Some(&e) = touching[v].iter().find(|&&e| alive[e]) else {
                continue;
            };
            alive[e] = false;
            let (p, q, _) = edges[e];
            for w in [p, q] {
                degree[w] -= 1;
                if degree[w] == 1 {
                    loose.push(w);
                }
            }
        }

        // Each edge both ways; the faces on their left, walked round.
        let half: Vec<(usize, usize, usize)> = edges
            .iter()
            .enumerate()
            .filter(|(e, _)| alive[*e])
            .flat_map(|(e, &(p, q, _))| [(p, q, e), (q, p, e)])
            .collect();
        let mut out_of: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (h, &(p, _, _)) in half.iter().enumerate() {
            out_of[p].push(h);
        }
        let angle = |h: usize| {
            let (p, q, _) = half[h];
            let d = nodes.pts[q] - nodes.pts[p];
            d.y.atan2(d.x)
        };
        for list in out_of.iter_mut() {
            list.sort_by(|a, b| angle(*a).total_cmp(&angle(*b)));
        }
        // The half edge going back along `h`.
        let back = |h: usize| h ^ 1;
        let mut face_of: Vec<Option<usize>> = vec![None; half.len()];
        let mut walked = vec![false; half.len()];
        let mut faces: Vec<(Vec<Point>, f64)> = Vec::new();
        // The nodes round each face, in the order of its points.
        let mut face_nodes: Vec<Vec<usize>> = Vec::new();
        for start in 0..half.len() {
            if walked[start] {
                continue;
            }
            let mut round = Vec::new();
            let mut h = start;
            while !walked[h] {
                walked[h] = true;
                round.push(h);
                let (_, q, _) = half[h];
                let list = &out_of[q];
                let Some(at) = list.iter().position(|&x| x == back(h)) else {
                    break;
                };
                h = list[(at + list.len() - 1) % list.len()];
            }
            let pts: Vec<Point> = round.iter().map(|&h| nodes.pts[half[h].0]).collect();
            let a = signed_area(&pts);
            if pts.len() >= 3 && a > LEAST_FACE * whole {
                for &h in &round {
                    face_of[h] = Some(faces.len());
                }
                faces.push((pts, a));
                face_nodes.push(round.iter().map(|&h| half[h].0).collect());
            }
        }
        if faces.len() < 2 {
            return None;
        }

        // The name of each face, from the points given.
        let mut name: Vec<Option<FaceName>> = vec![None; faces.len()];
        for (p, n) in names {
            if let Some(f) = faces.iter().position(|(pts, _)| inside(pts, *p)) {
                name[f] = Some(*n);
            }
        }
        let named = name.iter().filter(|n| n.is_some()).count() >= 2;

        // Each face's patch over its own outline and corners. Its corners
        // are known where the creases bounding it meet the outline or one
        // another and its outline turns there (not where a crease runs on
        // straight past the end of another): only those missing are looked
        // for along its outline.
        let mut alive_degree = vec![0usize; n];
        for (e, &(p, q, _)) in edges.iter().enumerate() {
            if alive[e] {
                alive_degree[p] += 1;
                alive_degree[q] += 1;
            }
        }
        let least_turn = 1.0 - KNOWN_CORNER_DEGREES.to_radians().cos();
        let mut made: Vec<Option<Face>> = faces
            .iter()
            .zip(&face_nodes)
            .map(|((pts, _), round)| {
                let ring = Ring::new(&polygon(pts))?;
                let given = fixed.iter().rev().find(|(at, _)| inside(pts, *at));
                if let Some(s) =
                    given.and_then(|(_, c)| ring.corners_at(c, HAND_CORNER_REACH * diag))
                {
                    return Face::over(pts, Patch::new(ring, s));
                }
                let reach = ring.length() * KNOWN_CORNER_REACH;
                let known: Vec<Point> = round
                    .iter()
                    .filter(|&&v| alive_degree[v] >= 3)
                    .map(|&v| nodes.pts[v])
                    .filter(|p| ring.turn(ring.nearest(*p), reach) > least_turn)
                    .collect();
                let mut s = ring.corners_with(&known);
                let mut taken = [false; 4];
                for p in by_hand {
                    if let Some((k, put)) = ring.corner_put(s, *p, ON_EDGE * diag, taken) {
                        s = put;
                        taken[k] = true;
                    }
                }
                Face::over(pts, Patch::new(ring, s))
            })
            .collect();

        // Faces next to each other: the creases they share, as the nodes
        // along them and how long they are.
        let mut kept = vec![false; creases.len()];
        let mut shared: std::collections::HashMap<(usize, usize), (Vec<usize>, f64)> =
            std::collections::HashMap::new();
        for h in (0..half.len()).step_by(2) {
            let (p, q, e) = half[h];
            let (Some(f), Some(g)) = (face_of[h], face_of[h + 1]) else {
                continue;
            };
            if f == g || made[f].is_none() || made[g].is_none() {
                continue;
            }
            let line = edges[e].2;
            if line == 0 {
                continue;
            }
            if let Some(c) = crease_line.iter().position(|l| *l == Some(line)) {
                kept[c] = true;
            }
            let entry = shared.entry((f.min(g), f.max(g))).or_default();
            entry.0.extend([p, q]);
            entry.1 += (nodes.pts[q] - nodes.pts[p]).hypot();
        }
        if !kept.iter().any(|k| *k) {
            return None;
        }
        // The two ends of each shared stretch: its two nodes furthest apart.
        let ends: std::collections::HashMap<(usize, usize), (Point, Point, f64)> = shared
            .into_iter()
            .filter_map(|(pair, (list, len))| {
                let mut best: Option<(f64, Point, Point)> = None;
                for (i, &a) in list.iter().enumerate() {
                    for &b in &list[i + 1..] {
                        let (pa, pb) = (nodes.pts[a], nodes.pts[b]);
                        let d = (pb - pa).hypot();
                        if best.is_none_or(|(bd, ..)| d > bd) {
                            best = Some((d, pa, pb));
                        }
                    }
                }
                best.filter(|(d, ..)| *d > diag * 1e-6)
                    .map(|(_, a, b)| (pair, (a, b, len)))
            })
            .collect();

        // Each named face turned as it stands on the box: the crease it
        // shares with each named face beside it on the side of its flat box
        // that the box puts there (the longest creases count most).
        if named {
            for f in 0..faces.len() {
                let Some(a) = name[f] else {
                    continue;
                };
                let mut votes = [0.0; 4];
                for (&(x, y), &(p, q, len)) in &ends {
                    let g = match (x == f, y == f) {
                        (true, _) => y,
                        (_, true) => x,
                        _ => continue,
                    };
                    let (Some(b), Some(face)) = (name[g], made[f].as_ref()) else {
                        continue;
                    };
                    if let Some(want) = a.side_toward(b) {
                        let (has, _) = face.patch.place(p.midpoint(q));
                        votes[(has + 4 - want) % 4] += len;
                    }
                }
                let by = (0..4)
                    .max_by(|i, j| votes[*i].total_cmp(&votes[*j]))
                    .unwrap_or(0);
                if by != 0 && votes[by] > 0.0 {
                    if let Some(face) = made[f].take() {
                        made[f] = face.turned(by);
                    }
                }
            }
        }

        // The net: the largest face as it lies, then one face at a time,
        // the one sharing the longest crease with a face already laid,
        // upright ones first.
        let root = (0..faces.len())
            .filter(|&f| made[f].is_some())
            .max_by(|&a, &b| faces[a].1.total_cmp(&faces[b].1))?;
        let mut order = vec![root];
        loop {
            let mut next: Option<(f64, usize, Sim)> = None;
            for (&(f, g), &(p, q, len)) in &ends {
                let (laid, new) = match (order.contains(&f), order.contains(&g)) {
                    (true, false) => (f, g),
                    (false, true) => (g, f),
                    _ => continue,
                };
                let (Some(a), Some(b)) = (made[laid].as_ref(), made[new].as_ref()) else {
                    continue;
                };
                let (ap, aq) = (a.net.apply(a.flat(p)), a.net.apply(a.flat(q)));
                if let Some(sim) = Sim::through(b.flat(p), b.flat(q), ap, aq) {
                    // A face laid upright, as it stands on the cloth, comes
                    // first: so the contents run round the sides of a box
                    // and the net is cut along its lid.
                    let upright = sim.s.x / sim.s.hypot().max(1e-12);
                    let score = len * (0.5 + 0.5 * upright);
                    if next.as_ref().is_none_or(|(l, ..)| score > *l) {
                        next = Some((score, new, sim));
                    }
                }
            }
            let Some((_, new, sim)) = next else {
                break;
            };
            if let Some(face) = made[new].as_mut() {
                face.net = sim;
            }
            order.push(new);
        }

        let names: Vec<Option<FaceName>> = order.iter().map(|&f| name[f]).collect();
        let laid: Vec<Face> = order.iter().filter_map(|&f| made[f].take()).collect();
        let (mut lo, mut hi) = (Vec2::new(f64::MAX, f64::MAX), Vec2::new(f64::MIN, f64::MIN));
        for f in &laid {
            for c in [
                Vec2::ZERO,
                Vec2::new(f.w, 0.0),
                Vec2::new(f.w, f.h),
                Vec2::new(0.0, f.h),
            ] {
                let z = f.net.apply(c);
                lo = Vec2::new(lo.x.min(z.x), lo.y.min(z.y));
                hi = Vec2::new(hi.x.max(z.x), hi.y.max(z.y));
            }
        }
        let size = hi - lo;
        if !(size.x.is_finite() && size.y.is_finite() && size.x > 1e-9 && size.y > 1e-9) {
            return None;
        }
        // The same net opened out from each face in turn, for what lies
        // mostly on that face (see [`Faces::at_from`]).
        let place = |f: usize| order.iter().position(|&o| o == f);
        let mut links: Vec<Link> = ends
            .iter()
            .filter_map(|(&(f, g), &(p, q, len))| Some((place(f)?, place(g)?, p, q, len)))
            .collect();
        links.sort_by_key(|a| (a.0, a.1));
        let rooted: Vec<Vec<Option<Sim>>> = (0..laid.len())
            .map(|r| unfold(&laid, &links, r, laid[r].net, named, None))
            .collect();
        let next_to: Vec<(usize, usize)> = links.iter().map(|l| (l.0, l.1)).collect();
        // A net folded over itself: faces drawn on top of each other.
        let quads: Vec<Vec<Point>> = laid
            .iter()
            .map(|f| {
                [
                    Vec2::ZERO,
                    Vec2::new(f.w, 0.0),
                    Vec2::new(f.w, f.h),
                    Vec2::new(0.0, f.h),
                ]
                .map(|c| f.net.apply(c).to_point())
                .to_vec()
            })
            .collect();
        let tangled = quads.iter().enumerate().any(|(i, a)| {
            quads[i + 1..].iter().any(|b| {
                let least = signed_area(a).min(signed_area(b));
                overlap(a, b) > MOST_OVERLAP * least
            })
        });
        Some(Faces {
            faces: laid,
            origin: lo,
            size,
            kept,
            rooted,
            tangled,
            names,
            named,
            links,
            next_to,
        })
    }

    /// The net a sticker lying mostly on face `root` folds over, seen over
    /// the box from `lo` to `hi` on the cloth: with two faces named or
    /// more, the faces across the creases nearest its middle are laid
    /// first (see [`unfold`]), so it folds onto the lid from the face whose
    /// edge with the lid it is seen beside, and round the corner itself
    /// from the face the lid stands upright on; otherwise the net opened
    /// out from `root` (see [`Faces::at_from`]).
    pub fn sticker_net(&self, root: usize, lo: Point, hi: Point) -> Net {
        let plain = || Net {
            at: self.rooted.get(root).cloned().unwrap_or_default(),
        };
        let Some(start) = self.faces.get(root).map(|f| f.net) else {
            return plain();
        };
        if !self.named {
            return plain();
        }
        let middle = lo.midpoint(hi);
        let far: Vec<f64> = self
            .links
            .iter()
            .map(|l| (nearest_on(l.2, l.3, middle) - middle).hypot())
            .collect();
        let tie = NEAR_TIE * (hi - lo).hypot();
        if !far.iter().all(|f| f.is_finite()) || !tie.is_finite() {
            return plain();
        }
        Net {
            at: unfold(
                &self.faces,
                &self.links,
                root,
                start,
                true,
                Some((&far, tie)),
            ),
        }
    }

    /// [`Faces::at_from`] over net `net` (see [`Faces::sticker_net`]).
    pub fn at_through(&self, net: &Net, k: usize, u: f64, v: f64) -> Point {
        let z = self.origin + Vec2::new(u * self.size.x, v * self.size.y);
        let sim = net.at.get(k).copied().flatten();
        match (self.faces.get(k), sim) {
            (Some(f), Some(s)) => match s.undo(z) {
                Some(l) => f.extended(l),
                None => self.at(u, v),
            },
            _ => self.at_on(k, u, v),
        }
    }

    /// [`Faces::reaches`] over net `net` (see [`Faces::sticker_net`]).
    pub fn reaches_through(&self, lo: Point, hi: Point, k: usize, net: &Net, margin: f64) -> bool {
        let Some(f) = self.faces.get(k) else {
            return false;
        };
        let sim = net.at.get(k).copied().flatten().unwrap_or(f.net);
        self.box_reaches(lo, hi, f, sim, margin)
    }

    /// The name face `k` was given by hand, if any.
    pub fn name(&self, k: usize) -> Option<FaceName> {
        self.names.get(k).copied().flatten()
    }

    /// A point well inside face `k`: the middle of its patch.
    pub fn middle(&self, k: usize) -> Option<Point> {
        self.faces.get(k).map(|f| f.patch.at(0.5, 0.5))
    }

    /// Names the faces might have as the sides of a box seen from above
    /// and in front, worked out from where they lie: the face highest up,
    /// above every face beside it, is the top; the largest face beside it
    /// (or the largest of all, with no top) the front; the faces beside
    /// the front the left and right sides, or the bottom when below it.
    /// None for the faces it cannot tell, and for all of them with more
    /// than six faces, or a name taken twice.
    pub fn guessed_names(&self) -> Vec<Option<FaceName>> {
        let n = self.faces.len();
        let mut out = vec![None; n];
        if !(2..=6).contains(&n) {
            return out;
        }
        let middle: Vec<Point> = self.faces.iter().map(|f| centroid(&f.outline)).collect();
        let area: Vec<f64> = self
            .faces
            .iter()
            .map(|f| signed_area(&f.outline).abs())
            .collect();
        let beside = |k: usize| -> Vec<usize> {
            self.next_to
                .iter()
                .filter_map(|&(a, b)| {
                    if a == k {
                        Some(b)
                    } else if b == k {
                        Some(a)
                    } else {
                        None
                    }
                })
                .collect()
        };
        // Clearly above: by a tenth of the cloth's height.
        let (lo, hi) = self
            .faces
            .iter()
            .flat_map(|f| f.outline.iter())
            .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
        let clear = 0.1 * (hi - lo).max(0.0);
        let top = (0..n)
            .filter(|&k| {
                let near = beside(k);
                !near.is_empty() && near.iter().all(|&g| middle[g].y < middle[k].y - clear)
            })
            .max_by(|a, b| middle[*a].y.total_cmp(&middle[*b].y));
        let pool: Vec<usize> = match top {
            Some(t) => beside(t),
            None => (0..n).collect(),
        };
        let Some(front) = pool
            .iter()
            .copied()
            .max_by(|a, b| area[*a].total_cmp(&area[*b]))
        else {
            return out;
        };
        out[front] = Some(FaceName::Front);
        if let Some(t) = top {
            out[t] = Some(FaceName::Top);
        }
        for g in beside(front) {
            if out[g].is_some() {
                continue;
            }
            let d = middle[g] - middle[front];
            out[g] = Some(if -d.y > d.x.abs() {
                FaceName::Bottom
            } else if d.x > 0.0 {
                FaceName::Right
            } else {
                FaceName::Left
            });
        }
        // A name taken twice tells nothing: the faces are not a box's.
        let twice = FaceName::ALL
            .iter()
            .any(|m| out.iter().filter(|o| **o == Some(*m)).count() > 1);
        if twice {
            return vec![None; n];
        }
        out
    }

    /// Whether the net is folded over itself, some faces drawn on top of
    /// others: as while a box is half drawn, one crease making a face of
    /// two sides that bends round a corner.
    pub fn tangled(&self) -> bool {
        self.tangled
    }

    /// The point of the net at `(u, v)` on face `k`, with the net opened
    /// out from face `root` (see [`Faces::at_on`]): so whatever lies
    /// mostly on face `root` runs on over each of its edges onto the face
    /// beyond, as a sticker folds over the edge of a box, even where the
    /// net is cut there.
    pub fn at_from(&self, root: usize, k: usize, u: f64, v: f64) -> Point {
        let z = self.origin + Vec2::new(u * self.size.x, v * self.size.y);
        let sim = self
            .rooted
            .get(root)
            .and_then(|r| r.get(k))
            .copied()
            .flatten();
        match (self.faces.get(k), sim) {
            (Some(f), Some(s)) => match s.undo(z) {
                Some(l) => f.extended(l),
                None => self.at(u, v),
            },
            _ => self.at_on(k, u, v),
        }
    }

    /// How much of the box from `lo` to `hi` (net, 0 to 1 across and up)
    /// lies on each face's flat box, as a share of the box; for a box
    /// with no width or height, 1 on each face it touches.
    pub fn shares(&self, lo: Point, hi: Point) -> Vec<f64> {
        let thin = (hi.x - lo.x) < 1e-12 || (hi.y - lo.y) < 1e-12;
        let area = ((hi.x - lo.x) * (hi.y - lo.y)).max(1e-18);
        self.net_boxes()
            .iter()
            .map(|c| {
                let (mut a, mut b) = (
                    Point::new(f64::MAX, f64::MAX),
                    Point::new(f64::MIN, f64::MIN),
                );
                for p in c {
                    a = Point::new(a.x.min(p.x), a.y.min(p.y));
                    b = Point::new(b.x.max(p.x), b.y.max(p.y));
                }
                if thin {
                    let touches = lo.x <= b.x && hi.x >= a.x && lo.y <= b.y && hi.y >= a.y;
                    return if touches { 1.0 } else { 0.0 };
                }
                let w = (hi.x.min(b.x) - lo.x.max(a.x)).max(0.0);
                let h = (hi.y.min(b.y) - lo.y.max(a.y)).max(0.0);
                w * h / area
            })
            .collect()
    }

    /// The face the box from `lo` to `hi` (net, 0 to 1) lies on most; the
    /// one whose middle is nearest when it lies on none.
    pub fn home(&self, lo: Point, hi: Point) -> usize {
        let shares = self.shares(lo, hi);
        if let Some((k, _)) = shares
            .iter()
            .enumerate()
            .filter(|(_, s)| **s > 1e-9)
            .max_by(|a, b| a.1.total_cmp(b.1))
        {
            return k;
        }
        let mid = lo.midpoint(hi);
        let boxes = self.net_boxes();
        let far = |k: usize| {
            let c = boxes[k];
            let m = Point::new((c[0].x + c[2].x) / 2.0, (c[0].y + c[2].y) / 2.0);
            (m - mid).hypot()
        };
        (0..boxes.len())
            .min_by(|&a, &b| far(a).total_cmp(&far(b)))
            .unwrap_or(0)
    }

    /// Where each face's flat box lies in the net, its corners bottom-left
    /// first, the net's box being 0 to 1 across and up.
    pub fn net_boxes(&self) -> Vec<[Point; 4]> {
        self.faces
            .iter()
            .map(|f| {
                [
                    Vec2::ZERO,
                    Vec2::new(f.w, 0.0),
                    Vec2::new(f.w, f.h),
                    Vec2::new(0.0, f.h),
                ]
                .map(|c| {
                    let z = f.net.apply(c) - self.origin;
                    Point::new(z.x / self.size.x, z.y / self.size.y)
                })
            })
            .collect()
    }

    /// Whether the box from `lo` to `hi` (net, 0 to 1) reaches face `k`'s
    /// flat box in the net, opened out from face `root` when given (see
    /// [`Faces::at_from`]), within `margin` of it: when it does not, none
    /// of it lands on that face.
    pub fn reaches(
        &self,
        lo: Point,
        hi: Point,
        k: usize,
        root: Option<usize>,
        margin: f64,
    ) -> bool {
        let Some(f) = self.faces.get(k) else {
            return false;
        };
        let sim = root
            .and_then(|r| self.rooted.get(r))
            .and_then(|r| r.get(k))
            .copied()
            .flatten()
            .unwrap_or(f.net);
        self.box_reaches(lo, hi, f, sim, margin)
    }

    /// Whether the box from `lo` to `hi` (net, 0 to 1) comes within
    /// `margin` of face `f`'s flat box laid by `sim`.
    fn box_reaches(&self, lo: Point, hi: Point, f: &Face, sim: Sim, margin: f64) -> bool {
        let (mut a, mut b) = (
            Point::new(f64::MAX, f64::MAX),
            Point::new(f64::MIN, f64::MIN),
        );
        for c in [
            Vec2::ZERO,
            Vec2::new(f.w, 0.0),
            Vec2::new(f.w, f.h),
            Vec2::new(0.0, f.h),
        ] {
            let z = sim.apply(c) - self.origin;
            let p = Point::new(z.x / self.size.x, z.y / self.size.y);
            a = Point::new(a.x.min(p.x), a.y.min(p.y));
            b = Point::new(b.x.max(p.x), b.y.max(p.y));
        }
        // Not a number (a broken file): kept, to be safe.
        if !(lo.x.is_finite() && lo.y.is_finite() && hi.x.is_finite() && hi.y.is_finite()) {
            return true;
        }
        lo.x <= b.x + margin && hi.x >= a.x - margin && lo.y <= b.y + margin && hi.y >= a.y - margin
    }

    /// How wide and tall the net is.
    pub fn size(&self) -> (f64, f64) {
        (self.size.x, self.size.y)
    }

    /// How many faces the cloth is split into.
    pub fn len(&self) -> usize {
        self.faces.len()
    }

    /// Never: a cloth split by creases has two faces or more.
    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// The outline of face `k` (in the order laid in the net), anticlockwise.
    pub fn outline(&self, k: usize) -> &[Point] {
        self.faces
            .get(k)
            .map(|f| f.outline.as_slice())
            .unwrap_or(&[])
    }

    /// The point of the net at `(u, v)` on face `k`, carried on past
    /// its edges (see [`Face::extended`]): what lies on the net beside
    /// the face goes just past it, to be hidden by its outline.
    pub fn at_on(&self, k: usize, u: f64, v: f64) -> Point {
        let z = self.origin + Vec2::new(u * self.size.x, v * self.size.y);
        match self.faces.get(k).and_then(|f| Some((f, f.net.undo(z)?))) {
            Some((f, l)) => f.extended(l),
            None => self.at(u, v),
        }
    }

    /// The face the cloth's point `p` lies on as it is seen, and the
    /// point of the net (0 to 1 across and up its box) it is there: None
    /// off every face.
    pub fn unit_of(&self, p: Point) -> Option<(usize, Point)> {
        let k = self.seen_on(p)?;
        let f = &self.faces[k];
        // The face's own (u, v) of p, by Newton's steps from its middle.
        let (mut u, mut v) = (0.5, 0.5);
        for _ in 0..40 {
            let r = p - f.patch.at(u, v);
            if r.hypot() < 1e-9 * (f.w + f.h).max(1e-9) {
                break;
            }
            let e = 1e-4;
            let du = (f.patch.at(u + e, v) - f.patch.at(u - e, v)) / (2.0 * e);
            let dv = (f.patch.at(u, v + e) - f.patch.at(u, v - e)) / (2.0 * e);
            let det = du.x * dv.y - du.y * dv.x;
            if det.abs() < 1e-18 {
                break;
            }
            u = (u + (r.x * dv.y - r.y * dv.x) / det).clamp(0.0, 1.0);
            v = (v + (du.x * r.y - du.y * r.x) / det).clamp(0.0, 1.0);
        }
        let z = f.net.apply(Vec2::new(u * f.w, v * f.h)) - self.origin;
        (self.size.x > 1e-12 && self.size.y > 1e-12)
            .then(|| (k, Point::new(z.x / self.size.x, z.y / self.size.y)))
    }

    /// The face the cloth's point `p` lies on as it is seen; None off
    /// every face.
    pub fn seen_on(&self, p: Point) -> Option<usize> {
        use crate::geometry::Shape as _;
        self.faces
            .iter()
            .position(|f| polygon(&f.outline).contains(p))
    }

    /// Whether crease `k` of those given splits the cloth.
    pub fn is_kept(&self, k: usize) -> bool {
        self.kept.get(k).copied().unwrap_or(false)
    }

    /// The four corners of each face, bottom-left first, as they lie on
    /// the cloth.
    pub fn corners(&self) -> Vec<[Point; 4]> {
        self.faces.iter().map(|f| f.patch.corners()).collect()
    }

    #[cfg(test)]
    /// Whether the net's point at `(u, v)` lies on a face, not between.
    fn on_face(&self, u: f64, v: f64) -> bool {
        let z = self.origin + Vec2::new(u * self.size.x, v * self.size.y);
        self.faces.iter().any(|f| {
            f.net
                .undo(z)
                .is_some_and(|l| l.x >= 0.0 && l.y >= 0.0 && l.x <= f.w && l.y <= f.h)
        })
    }

    /// The point of the net at `(u, v)` (0 to 1 across and up its box) on
    /// the cloth: on the face it lies on, or, between the faces of the
    /// net, on the nearest face's edge.
    pub fn at(&self, u: f64, v: f64) -> Point {
        let z = self.origin + Vec2::new(u * self.size.x, v * self.size.y);
        let mut best: Option<(f64, &Face, Vec2)> = None;
        for f in &self.faces {
            let Some(l) = f.net.undo(z) else {
                continue;
            };
            let out_x = (-l.x).max(l.x - f.w).max(0.0);
            let out_y = (-l.y).max(l.y - f.h).max(0.0);
            let off = out_x.hypot(out_y) * f.net.s.hypot();
            if off <= 1e-9 {
                return f.patch.at(l.x / f.w, l.y / f.h);
            }
            if best.as_ref().is_none_or(|(d, ..)| off < *d) {
                best = Some((off, f, l));
            }
        }
        match best {
            Some((_, f, l)) => f.patch.at(l.x / f.w, l.y / f.h),
            None => self
                .faces
                .first()
                .map(|f| f.patch.at(u, v))
                .unwrap_or(Point::ZERO),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(pts: &[(f64, f64)]) -> Ring {
        let pts: Vec<Point> = pts.iter().map(|&(x, y)| Point::new(x, y)).collect();
        Ring::new(&polygon(&pts)).expect("an outline")
    }

    fn line(pts: &[(f64, f64)]) -> Vec<Point> {
        pts.iter().map(|&(x, y)| Point::new(x, y)).collect()
    }

    fn near(a: Point, b: Point, tol: f64) -> bool {
        (a - b).hypot() <= tol
    }

    /// A corner put by hand moves the nearest corner of the face whose edge
    /// it lies on and no other; one that would turn a face's corners out of
    /// order moves none, and with none put the faces are as before.
    #[test]
    fn a_corner_put_by_hand_moves_the_corner_of_its_own_face() {
        let outline = ring(&[(0.0, 0.0), (200.0, 0.0), (200.0, 100.0), (0.0, 100.0)]);
        let crease = [line(&[(100.0, 0.0), (100.0, 100.0)])];
        let plain = Faces::new(&outline, &crease).expect("faces").corners();
        let same = Faces::with_corners(
            &outline,
            &crease,
            &line(&[(0.0, 0.0), (200.0, 0.0), (200.0, 100.0), (0.0, 100.0)]),
        )
        .expect("faces")
        .corners();
        assert_eq!(plain, same);
        // The top-left corner put down the left side, to 80.
        let put = Faces::with_corners(
            &outline,
            &crease,
            &line(&[(0.0, 0.0), (200.0, 0.0), (200.0, 100.0), (0.0, 80.0)]),
        )
        .expect("faces")
        .corners();
        let has = |four: &[Point; 4], p: (f64, f64)| {
            four.iter().any(|q| near(*q, Point::new(p.0, p.1), 1e-6))
        };
        let left = put
            .iter()
            .position(|f| has(f, (0.0, 0.0)))
            .expect("left face");
        let right = put
            .iter()
            .position(|f| has(f, (200.0, 0.0)))
            .expect("right face");
        assert!(has(&put[left], (0.0, 80.0)), "{:?}", put[left]);
        assert!(!has(&put[left], (0.0, 100.0)), "{:?}", put[left]);
        let was = plain
            .iter()
            .position(|f| has(f, (200.0, 0.0)))
            .expect("right face");
        assert_eq!(put[right], plain[was]);
        // A corner off every face's edge moves nothing.
        let off = Faces::with_corners(&outline, &crease, &line(&[(50.0, 50.0)]))
            .expect("faces")
            .corners();
        assert_eq!(off, plain);
    }

    #[test]
    fn one_crease_on_a_flat_page_changes_nothing() {
        let outline = ring(&[(0.0, 0.0), (200.0, 0.0), (200.0, 100.0), (0.0, 100.0)]);
        let faces = Faces::new(&outline, &[line(&[(120.0, 0.0), (120.0, 100.0)])]).expect("faces");
        assert_eq!(faces.len(), 2);
        assert!(faces.is_kept(0));
        let (w, h) = faces.size();
        assert!(
            (w - 200.0).abs() < 0.5 && (h - 100.0).abs() < 0.5,
            "{w} x {h}"
        );
        for (u, v) in [
            (0.1, 0.2),
            (0.5, 0.5),
            (0.59, 0.9),
            (0.61, 0.1),
            (0.95, 0.95),
        ] {
            let p = faces.at(u, v);
            assert!(
                near(p, Point::new(200.0 * u, 100.0 * v), 0.5),
                "{u},{v} -> {p:?}"
            );
        }
    }

    #[test]
    fn a_crease_can_stop_on_another_one() {
        // The lid of a box above its front and its side: a crease across
        // and one up from the bottom that stops on it, drawn a little past
        // both the bottom and the crease across.
        let outline = ring(&[(0.0, 0.0), (200.0, 0.0), (200.0, 200.0), (0.0, 200.0)]);
        let creases = [
            line(&[(0.0, 120.0), (200.0, 120.0)]),
            line(&[(100.0, -4.0), (100.0, 124.0)]),
        ];
        let faces = Faces::new(&outline, &creases).expect("faces");
        assert_eq!(faces.len(), 3);
        assert!(faces.is_kept(0) && faces.is_kept(1));
        for (u, v) in [
            (0.25, 0.3),
            (0.75, 0.3),
            (0.5, 0.8),
            (0.1, 0.59),
            (0.9, 0.61),
        ] {
            let p = faces.at(u, v);
            assert!(
                near(p, Point::new(200.0 * u, 200.0 * v), 0.8),
                "{u},{v} -> {p:?}"
            );
        }
    }

    #[test]
    fn a_crease_a_little_short_still_meets_and_one_far_short_splits_nothing() {
        let outline = ring(&[(0.0, 0.0), (200.0, 0.0), (200.0, 100.0), (0.0, 100.0)]);
        let faces = Faces::new(&outline, &[line(&[(100.0, 4.0), (100.0, 97.0)])]).expect("faces");
        assert_eq!(faces.len(), 2);
        assert!(Faces::new(&outline, &[line(&[(100.0, 30.0), (100.0, 97.0)])]).is_none());
        let faces = Faces::new(
            &outline,
            &[
                line(&[(100.0, 0.0), (100.0, 100.0)]),
                line(&[(150.0, 40.0), (150.0, 60.0)]),
            ],
        )
        .expect("faces");
        assert!(faces.is_kept(0) && !faces.is_kept(1));
    }

    #[test]
    fn a_crease_stopping_short_inside_the_cloth_meets_the_outline_from_further_off() {
        // A crease drawn up from a shirt's armpit stopping a little above
        // it (15 of a 224 diagonal): inside the cloth it meets the outline
        // all the same. One running as far past the outline is cut where
        // it crosses it, as before.
        let outline = ring(&[(0.0, 0.0), (200.0, 0.0), (200.0, 100.0), (0.0, 100.0)]);
        let faces = Faces::new(&outline, &[line(&[(100.0, 15.0), (100.0, 97.0)])]).expect("faces");
        assert_eq!(faces.len(), 2);
        let faces = Faces::new(&outline, &[line(&[(100.0, -15.0), (100.0, 97.0)])]).expect("faces");
        assert_eq!(faces.len(), 2);
    }

    #[test]
    fn a_box_seen_from_a_corner_opens_into_its_net() {
        // Lid, front and side of a box seen from above a front corner:
        // a curved crease along the lid's front edges and one down the
        // front corner.
        let outline = ring(&[
            (0.0, 40.0),
            (100.0, 0.0),
            (220.0, 50.0),
            (220.0, 150.0),
            (120.0, 200.0),
            (0.0, 150.0),
        ]);
        let creases = [
            line(&[
                (0.0, 140.0),
                (60.0, 112.0),
                (100.0, 100.0),
                (160.0, 118.0),
                (220.0, 140.0),
            ]),
            line(&[(100.0, 0.0), (100.0, 100.0)]),
        ];
        let faces = Faces::new(&outline, &creases).expect("faces");
        assert_eq!(faces.len(), 3);
        // Every point of the net lies on the cloth, and the seams agree:
        // points either side of a crease in the net lie close on the page.
        let (w, h) = faces.size();
        assert!(w > 150.0 && h > 150.0, "{w} x {h}");
        let inside = |p: Point| p.x > -1.0 && p.x < 221.0 && p.y > -1.0 && p.y < 201.0;
        for i in 0..=20 {
            for j in 0..=20 {
                let p = faces.at(i as f64 / 20.0, j as f64 / 20.0);
                assert!(
                    p.x.is_finite() && p.y.is_finite() && inside(p),
                    "{i},{j} -> {p:?}"
                );
            }
        }
        for i in 0..200 {
            for j in 0..200 {
                let (u, v) = (i as f64 / 200.0, j as f64 / 200.0);
                let on = [(u, v), (u + 0.002, v), (u, v + 0.002)];
                if !on.iter().all(|&(u, v)| faces.on_face(u, v)) {
                    continue;
                }
                let a = faces.at(u, v);
                let b = faces.at(u + 0.002, v);
                let c = faces.at(u, v + 0.002);
                assert!(
                    near(a, b, 6.0) && near(a, c, 6.0),
                    "a tear at {u},{v}: {a:?} {b:?} {c:?}"
                );
            }
        }
    }

    /// A box half drawn: the crease along the lid's front and side edges
    /// alone leaves the front and the side one face, bent round the corner,
    /// whose net folds over the lid's; the crease down the corner opens it
    /// into a net that lies flat.
    #[test]
    fn a_box_half_drawn_is_tangled_until_its_corner_is_drawn() {
        let outline = ring(&[
            (0.0, 0.0),
            (100.0, 0.0),
            (140.0, 30.0),
            (140.0, 90.0),
            (40.0, 90.0),
            (0.0, 60.0),
        ]);
        let lid = line(&[(0.0, 60.0), (100.0, 60.0), (140.0, 90.0)]);
        let corner = line(&[(100.0, 0.0), (100.0, 60.0)]);
        let half = Faces::new(&outline, std::slice::from_ref(&lid)).expect("faces");
        assert!(half.tangled());
        let whole = Faces::new(&outline, &[lid, corner]).expect("faces");
        assert_eq!(whole.len(), 3);
        assert!(!whole.tangled());
        // A plain fold across a sheet lies flat.
        let sheet = ring(&[(0.0, 0.0), (100.0, 0.0), (100.0, 60.0), (0.0, 60.0)]);
        let fold = Faces::new(&sheet, &[line(&[(50.0, -1.0), (50.0, 61.0)])]).expect("faces");
        assert!(!fold.tangled());
    }

    #[test]
    fn a_sticker_over_a_box_corner_runs_straight_from_the_front_onto_lid_and_side() {
        // The box of the test below: lid above, front and side below it.
        // From the front the net is open at the corner between the lid
        // and the side. A sticker there goes on from the front over each
        // edge as the net lays it: its top on the lid, its right on the
        // side, as its lines do on the faces in a box's picture.
        let outline = ring(&[
            (0.0, 40.0),
            (100.0, 0.0),
            (220.0, 50.0),
            (220.0, 150.0),
            (120.0, 200.0),
            (0.0, 150.0),
        ]);
        let creases = [
            line(&[
                (0.0, 140.0),
                (60.0, 112.0),
                (100.0, 100.0),
                (160.0, 118.0),
                (220.0, 140.0),
            ]),
            line(&[(100.0, 0.0), (100.0, 100.0)]),
        ];
        let faces = Faces::new(&outline, &creases).expect("faces");
        let lid = faces.seen_on(Point::new(100.0, 150.0)).expect("lid");
        let front = faces.seen_on(Point::new(50.0, 60.0)).expect("front");
        let side = faces.seen_on(Point::new(160.0, 60.0)).expect("side");
        // The corner of the three faces, from the front: the front's
        // point nearest the outline's middle, (100, 100).
        let (mut cu, mut cv, mut best) = (0.0, 0.0, f64::MAX);
        for i in 0..=200 {
            for j in 0..=200 {
                let (u, v) = (i as f64 / 200.0, j as f64 / 200.0);
                let d = (faces.at_from(front, front, u, v) - Point::new(100.0, 100.0)).hypot();
                if d < best {
                    (cu, cv, best) = (u, v, d);
                }
            }
        }
        assert!(best < 2.0, "the corner is on the front: {best}");
        let step = 0.08;
        // Above the corner: on the lid.
        let up = faces.at_from(front, lid, cu, cv + step);
        assert_eq!(faces.seen_on(up), Some(lid));
        // Below it, to the left: on the front, as it is.
        let own = faces.at_from(front, front, cu - step, cv - step);
        assert_eq!(faces.seen_on(own), Some(front));
        // Below it, to the right: on the side.
        let right = faces.at_from(front, side, cu + step, cv - step);
        assert_eq!(faces.seen_on(right), Some(side));
    }

    #[test]
    fn a_sticker_folds_from_its_own_face_onto_each_one_beside_it() {
        // The box of the test above: lid, front and side, each next to
        // the other two. The net opens the box out with one seam cut; from
        // whichever face a sticker lies on, each face beside it is laid
        // against it along their crease, the cut seam included, when it
        // lies upright there; one that would lie turned is laid upright
        // against the third face instead, so every face stays upright.
        let outline = ring(&[
            (0.0, 40.0),
            (100.0, 0.0),
            (220.0, 50.0),
            (220.0, 150.0),
            (120.0, 200.0),
            (0.0, 150.0),
        ]);
        let creases = [
            line(&[
                (0.0, 140.0),
                (60.0, 112.0),
                (100.0, 100.0),
                (160.0, 118.0),
                (220.0, 140.0),
            ]),
            line(&[(100.0, 0.0), (100.0, 100.0)]),
        ];
        let faces = Faces::new(&outline, &creases).expect("faces");
        assert_eq!(faces.len(), 3);
        let mut pairs = 0;
        let mut seams = 0;
        for r in 0..faces.len() {
            for k in 0..faces.len() {
                if k == r {
                    continue;
                }
                // The crease the two share: the outline points of one lying
                // on the other's outline.
                let shared: Vec<Point> = faces.faces[r]
                    .outline
                    .iter()
                    .copied()
                    .filter(|p| faces.faces[k].outline.iter().any(|q| near(*p, *q, 1e-6)))
                    .collect();
                assert!(shared.len() >= 2, "faces {r} and {k} meet");
                pairs += 1;
                let (sr, sk) = (
                    faces.rooted[r][r].expect("root"),
                    faces.rooted[r][k].expect("laid"),
                );
                assert!(
                    sk.s.x / sk.s.hypot() > UPRIGHT,
                    "root {r}, face {k} turned: {:?}",
                    sk.s
                );
                let against = shared.iter().all(|p| {
                    let a = sr.apply(faces.faces[r].flat(*p));
                    let b = sk.apply(faces.faces[k].flat(*p));
                    (a - b).hypot() < 1.0
                });
                if against {
                    seams += 1;
                }
            }
        }
        assert_eq!(pairs, 6);
        // Of the six (two ways round each crease), the lid and the side
        // meet upright only one way: from the front each is laid against
        // it, from the lid or the side the front is, and the third face
        // is laid against the front.
        assert_eq!(seams, 4);
        // The face laid first stays where the net puts it.
        let (u, v) = (0.3, 0.2);
        assert!(near(faces.at_from(0, 0, u, v), faces.at_on(0, u, v), 1e-9));
        // A box lying mostly on one face is at home there.
        let b = faces.net_boxes()[1];
        let (lo, hi) = (b[0].lerp(b[2], 0.4), b[0].lerp(b[2], 0.6));
        assert_eq!(faces.home(lo, hi), 1);
    }

    #[test]
    fn a_point_seen_on_a_face_is_found_on_the_net() {
        // The same box: a point seen near its corner, where the net has a
        // gap, is found on the face it is seen on, and that face's point
        // of the net is where it is seen.
        let outline = ring(&[
            (0.0, 40.0),
            (100.0, 0.0),
            (220.0, 50.0),
            (220.0, 150.0),
            (120.0, 200.0),
            (0.0, 150.0),
        ]);
        let creases = [
            line(&[
                (0.0, 140.0),
                (60.0, 112.0),
                (100.0, 100.0),
                (160.0, 118.0),
                (220.0, 140.0),
            ]),
            line(&[(100.0, 0.0), (100.0, 100.0)]),
        ];
        let faces = Faces::new(&outline, &creases).expect("faces");
        for p in [
            Point::new(105.0, 105.0),
            Point::new(95.0, 95.0),
            Point::new(110.0, 150.0),
            Point::new(30.0, 60.0),
        ] {
            let (k, unit) = faces.unit_of(p).expect("on a face");
            assert!(
                near(faces.at_on(k, unit.x, unit.y), p, 1e-3),
                "{p:?} face {k}"
            );
        }
        assert!(faces.unit_of(Point::new(300.0, 300.0)).is_none());
    }

    #[test]
    fn a_face_meets_each_side_of_a_box_along_the_edge_the_box_puts_there() {
        use FaceName::*;
        assert_eq!(Front.side_toward(Top), Some(2));
        assert_eq!(Top.side_toward(Front), Some(0));
        assert_eq!(Top.side_toward(Right), Some(1));
        assert_eq!(Right.side_toward(Top), Some(2));
        assert_eq!(Right.side_toward(Front), Some(3));
        assert_eq!(Front.side_toward(Right), Some(1));
        assert_eq!(Left.side_toward(Front), Some(1));
        assert_eq!(Bottom.side_toward(Front), Some(2));
        assert_eq!(Back.side_toward(Right), Some(3));
        assert_eq!(Top.side_toward(Back), Some(2));
        // A face meets neither itself nor the one across from it.
        assert_eq!(Front.side_toward(Front), None);
        assert_eq!(Front.side_toward(Back), None);
        assert_eq!(Top.side_toward(Bottom), None);
    }

    #[test]
    fn named_faces_turn_as_on_the_box_and_a_sticker_folds_onto_each_face_beside_its_own() {
        // The box of the tests above: lid above, front and side below it.
        let outline = ring(&[
            (0.0, 40.0),
            (100.0, 0.0),
            (220.0, 50.0),
            (220.0, 150.0),
            (120.0, 200.0),
            (0.0, 150.0),
        ]);
        let creases = [
            line(&[
                (0.0, 140.0),
                (60.0, 112.0),
                (100.0, 100.0),
                (160.0, 118.0),
                (220.0, 140.0),
            ]),
            line(&[(100.0, 0.0), (100.0, 100.0)]),
        ];
        let names = [
            (Point::new(100.0, 150.0), FaceName::Top),
            (Point::new(50.0, 60.0), FaceName::Front),
            (Point::new(160.0, 60.0), FaceName::Right),
        ];
        let faces = Faces::named(&outline, &creases, &[], &names, &[]).expect("faces");
        assert_eq!(faces.len(), 3);
        let lid = faces.seen_on(Point::new(100.0, 150.0)).expect("lid");
        let front = faces.seen_on(Point::new(50.0, 60.0)).expect("front");
        let side = faces.seen_on(Point::new(160.0, 60.0)).expect("side");
        assert_eq!(faces.name(lid), Some(FaceName::Top));
        assert_eq!(faces.name(front), Some(FaceName::Front));
        assert_eq!(faces.name(side), Some(FaceName::Right));
        // Each face meets the others on the sides of its flat box the box
        // puts there: the lid's bottom against the front, its right
        // against the side; the side's left against the front.
        let side_of = |k: usize, p: Point| faces.faces[k].patch.place(p).0;
        assert_eq!(side_of(lid, Point::new(50.0, 125.0)), 0);
        assert_eq!(side_of(lid, Point::new(160.0, 118.0)), 1);
        assert_eq!(side_of(front, Point::new(50.0, 125.0)), 2);
        assert_eq!(side_of(front, Point::new(100.0, 50.0)), 1);
        assert_eq!(side_of(side, Point::new(100.0, 50.0)), 3);
        assert_eq!(side_of(side, Point::new(160.0, 118.0)), 2);
        // From whichever face, each face beside it is laid against it
        // along their crease: from the side the lid too.
        for r in 0..3 {
            for k in 0..3 {
                if k == r {
                    continue;
                }
                let shared: Vec<Point> = faces.faces[r]
                    .outline
                    .iter()
                    .copied()
                    .filter(|p| faces.faces[k].outline.iter().any(|q| near(*p, *q, 1e-6)))
                    .collect();
                let (sr, sk) = (
                    faces.rooted[r][r].expect("root"),
                    faces.rooted[r][k].expect("laid"),
                );
                let against = shared.iter().all(|p| {
                    let a = sr.apply(faces.faces[r].flat(*p));
                    let b = sk.apply(faces.faces[k].flat(*p));
                    (a - b).hypot() < 1.0
                });
                assert!(against, "root {r}, face {k}");
            }
        }
        // A sticker on the side near the lid runs on straight onto the lid:
        // the side's point just below the crease and the lid's point just
        // above it, laid from the side, are next to each other on the cloth.
        let (mut cu, mut cv, mut best) = (0.0, 0.0, f64::MAX);
        let edge = Point::new(160.0, 118.0);
        for i in 0..=200 {
            for j in 0..=200 {
                let (u, v) = (i as f64 / 200.0, j as f64 / 200.0);
                let d = (faces.at_from(side, side, u, v) - edge).hypot();
                if d < best {
                    (cu, cv, best) = (u, v, d);
                }
            }
        }
        assert!(best < 2.0, "the edge is on the side: {best}");
        let mut over = None;
        for step in [0.01, -0.01] {
            for (du, dv) in [(step, 0.0), (0.0, step)] {
                let p = faces.at_from(side, lid, cu + du, cv + dv);
                if faces.seen_on(p) == Some(lid) {
                    over = Some(p);
                }
            }
        }
        let over = over.expect("past the side's top edge lies the lid");
        assert!((over - edge).hypot() < 10.0, "{over:?}");
    }

    #[test]
    fn a_sticker_on_named_faces_folds_onto_the_lid_over_the_edge_it_is_seen_beside() {
        // The same box, named. A sticker on the side by its edge with the
        // lid folds onto the lid over that edge; one on the corner of the
        // three faces folds onto the lid from the front, the lid upright
        // on it, as with no names.
        let outline = ring(&[
            (0.0, 40.0),
            (100.0, 0.0),
            (220.0, 50.0),
            (220.0, 150.0),
            (120.0, 200.0),
            (0.0, 150.0),
        ]);
        let creases = [
            line(&[
                (0.0, 140.0),
                (60.0, 112.0),
                (100.0, 100.0),
                (160.0, 118.0),
                (220.0, 140.0),
            ]),
            line(&[(100.0, 0.0), (100.0, 100.0)]),
        ];
        let names = [
            (Point::new(100.0, 150.0), FaceName::Top),
            (Point::new(50.0, 60.0), FaceName::Front),
            (Point::new(160.0, 60.0), FaceName::Right),
        ];
        let faces = Faces::named(&outline, &creases, &[], &names, &[]).expect("faces");
        let lid = faces.seen_on(Point::new(100.0, 150.0)).expect("lid");
        let front = faces.seen_on(Point::new(50.0, 60.0)).expect("front");
        let side = faces.seen_on(Point::new(160.0, 60.0)).expect("side");
        // Whether, in `net`, face `k` lies against face `r` along their
        // crease.
        let against = |net: &Net, r: usize, k: usize| {
            let shared: Vec<Point> = faces.faces[r]
                .outline
                .iter()
                .copied()
                .filter(|p| faces.faces[k].outline.iter().any(|q| near(*p, *q, 1e-6)))
                .collect();
            let (sr, sk) = (net.at[r].expect("laid"), net.at[k].expect("laid"));
            shared.len() >= 2
                && shared.iter().all(|p| {
                    let a = sr.apply(faces.faces[r].flat(*p));
                    let b = sk.apply(faces.faces[k].flat(*p));
                    (a - b).hypot() < 1.0
                })
        };
        let by_edge = faces.sticker_net(side, Point::new(150.0, 100.0), Point::new(175.0, 130.0));
        assert!(against(&by_edge, side, lid));
        assert!(!against(&by_edge, front, lid));
        let on_corner = faces.sticker_net(side, Point::new(86.0, 83.0), Point::new(116.0, 113.0));
        assert!(against(&on_corner, front, lid));
        assert!(against(&on_corner, side, front));
        // With no names, the net opened out from the sticker's face.
        let plain = Faces::new(&outline, &creases).expect("faces");
        let net = plain.sticker_net(side, Point::new(150.0, 100.0), Point::new(175.0, 130.0));
        for k in 0..3 {
            let (a, b) = (
                net.at[k].expect("laid"),
                plain.rooted[side][k].expect("laid"),
            );
            assert!((a.s - b.s).hypot() < 1e-12 && (a.t - b.t).hypot() < 1e-12);
        }
    }

    /// A tall box on a pallet seen from a little above (taken from a
    /// photo, y up): its lid a thin wedge with two very sharp tips and two
    /// blunt corners, one over the upright edge between front and side.
    /// Each face's corners are its own four corners, the lid's too.
    #[test]
    fn each_face_of_a_box_seen_from_low_down_finds_its_own_corners() {
        let outline = ring(&[
            (277.0, -197.0),
            (275.0, -905.0),
            (1042.0, -1013.0),
            (1240.0, -840.0),
            (1240.0, -172.0),
            (548.0, -138.0),
        ]);
        let creases = [
            line(&[(270.0, -197.0), (1042.0, -233.0), (1247.0, -172.0)]),
            line(&[(1042.0, -233.0), (1042.0, -1020.0)]),
        ];
        let faces = Faces::new(&outline, &creases).expect("faces");
        assert_eq!(faces.len(), 3);
        let want = [
            vec![
                (277.0, -197.0),
                (548.0, -138.0),
                (1240.0, -172.0),
                (1042.0, -233.0),
            ],
            vec![
                (277.0, -197.0),
                (1042.0, -233.0),
                (1042.0, -1013.0),
                (275.0, -905.0),
            ],
            vec![
                (1042.0, -233.0),
                (1240.0, -172.0),
                (1240.0, -840.0),
                (1042.0, -1013.0),
            ],
        ];
        for c in faces.corners() {
            let hit = want.iter().any(|w| {
                w.iter()
                    .all(|&(x, y)| c.iter().any(|p| near(*p, Point::new(x, y), 2.0)))
            });
            assert!(hit, "{c:?}");
        }
    }

    /// A face given its corners by hand keeps them, moved onto its
    /// outline; the other faces keep theirs. Corners lying away from the
    /// face's outline (its creases moved since) count for nothing.
    #[test]
    fn a_face_keeps_the_corners_put_on_it_by_hand() {
        let outline = ring(&[(0.0, 0.0), (200.0, 0.0), (200.0, 100.0), (0.0, 100.0)]);
        let creases = [line(&[(100.0, -5.0), (100.0, 105.0)])];
        let plain = Faces::new(&outline, &creases).expect("faces");
        let left = Point::new(50.0, 50.0);
        let put = [
            Point::new(0.0, 0.0),
            Point::new(100.0, 0.0),
            Point::new(100.0, 100.0),
            Point::new(0.0, 60.0),
        ];
        let moved = Faces::named(&outline, &creases, &[], &[], &[(left, put)]).expect("faces");
        let k = moved.seen_on(left).expect("left face");
        let c = moved.corners()[k];
        for p in put {
            assert!(c.iter().any(|q| near(*q, p, 1e-6)), "{c:?}");
        }
        for j in 0..moved.len() {
            if j != k {
                assert_eq!(moved.corners()[j], plain.corners()[j]);
            }
        }
        let away = put.map(|p| Point::new(p.x + 30.0, p.y));
        let ignored = Faces::named(&outline, &creases, &[], &[], &[(left, away)]).expect("faces");
        assert_eq!(ignored.corners(), plain.corners());
    }

    #[test]
    fn one_name_alone_changes_nothing_and_the_names_guessed_are_a_box() {
        let outline = ring(&[
            (0.0, 40.0),
            (100.0, 0.0),
            (220.0, 50.0),
            (220.0, 150.0),
            (120.0, 200.0),
            (0.0, 150.0),
        ]);
        let creases = [
            line(&[
                (0.0, 140.0),
                (60.0, 112.0),
                (100.0, 100.0),
                (160.0, 118.0),
                (220.0, 140.0),
            ]),
            line(&[(100.0, 0.0), (100.0, 100.0)]),
        ];
        let plain = Faces::new(&outline, &creases).expect("faces");
        let one = Faces::named(
            &outline,
            &creases,
            &[],
            &[(Point::new(100.0, 150.0), FaceName::Top)],
            &[],
        )
        .expect("faces");
        assert_eq!(plain.corners(), one.corners());
        for r in 0..3 {
            for k in 0..3 {
                let (a, b) = (
                    plain.rooted[r][k].expect("laid"),
                    one.rooted[r][k].expect("laid"),
                );
                assert!(
                    (a.s - b.s).hypot() < 1e-12 && (a.t - b.t).hypot() < 1e-9,
                    "root {r}, face {k}"
                );
            }
        }
        let guess = plain.guessed_names();
        let lid = plain.seen_on(Point::new(100.0, 150.0)).expect("lid");
        assert_eq!(guess[lid], Some(FaceName::Top));
        assert_eq!(
            guess
                .iter()
                .filter(|g| **g == Some(FaceName::Front))
                .count(),
            1
        );
        assert!(guess.iter().all(Option::is_some), "{guess:?}");
        // A plain fold across a sheet: no face above every other, so no top.
        let sheet = ring(&[(0.0, 0.0), (100.0, 0.0), (100.0, 60.0), (0.0, 60.0)]);
        let fold = Faces::new(&sheet, &[line(&[(50.0, -1.0), (50.0, 61.0)])]).expect("faces");
        let g = fold.guessed_names();
        assert!(!g.contains(&Some(FaceName::Top)), "{g:?}");
        assert_eq!(g.iter().filter(|n| n.is_some()).count(), 2);
    }
}
