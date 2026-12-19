//! Cloth: a clip frame whose own outline is a cloth its contents lie on.
//!
//! The frame stays an ordinary object (drawn with any tool, its nodes
//! moved, its corners rounded, built from overlaps): the cloth is worked
//! out from its outline each time the clip frame is drawn, so it follows
//! every change. A grid of `cols` x `rows` cells is laid over the outline
//! the way an envelope's frame lays a box (a Coons patch whose sides are
//! measured by length, the Original mapping of [`crate::envelope`], so a
//! short curl in a long side takes only its share; the outline's four
//! corners being the points nearest
//! the corners of its box), and the contents go onto it point by point,
//! the box they fill together spread over the whole cloth, so a page laid
//! in covers it edge to edge and bends along it inside as well as at its
//! edges. Inner grid points pulled by hand add their pull,
//! spread smoothly between the grid points, on top of where the outline
//! puts them; the pulls are kept when the outline changes, and Smooth Out
//! takes them away. Points on the edge always lie on the outline.

pub use crate::cloth_faces::FaceName;
use crate::cloth_faces::Faces;
use crate::cloth_outline::{Patch, Ring};
use crate::document::{Shape, ShapeKind};
use crate::geometry::{Affine, BezPath, Point, Rect, Shape as _, Vec2};
use crate::id::ShapeId;
use serde::{Deserialize, Serialize};

/// Point `p` given across and up box `b` (0 to 1) on the page.
pub fn from_unit(b: Rect, p: Point) -> Point {
    Point::new(b.x0 + b.width() * p.x, b.y0 + b.height() * p.y)
}

/// Point `p` of the page across and up box `b` (0 to 1).
pub fn to_unit(b: Rect, p: Point) -> Point {
    let w = if b.width() > 1e-12 { b.width() } else { 1.0 };
    let h = if b.height() > 1e-12 { b.height() } else { 1.0 };
    Point::new((p.x - b.x0) / w, (p.y - b.y0) / h)
}

/// The fewest columns or rows of a cloth's grid.
pub const MIN_CELLS: u8 = 2;
/// The most columns or rows of a cloth's grid.
pub const MAX_CELLS: u8 = 48;
/// Columns and rows of a new cloth.
pub const DEFAULT_CELLS: u8 = 12;

/// A crease drawn on a cloth, as an edge of a box (see
/// [`crate::cloth_faces`]): a line of points across and up the frame's box
/// (0 to 1) that ends on the outline or on another crease. The creases
/// split the cloth into faces, and the contents are spread over the faces
/// opened out flat.
/// Drawn with the pen, its points are where it turns, and each stretch
/// between two of them is straight or bent through a control point
/// (`bends`, one a stretch; none, or a shorter list, leaves the rest
/// straight). Drawn freehand, it is just its many points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClothCrease {
    pub points: Vec<Point>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bends: Vec<Option<Point>>,
}

/// How many straight pieces a bent stretch of a crease is followed by.
pub const CREASE_CURVE_STEPS: usize = 24;

impl ClothCrease {
    /// A crease through `points`, straight between them.
    pub fn straight(points: Vec<Point>) -> ClothCrease {
        ClothCrease {
            points,
            bends: Vec::new(),
        }
    }

    /// The control point bending stretch `i` (from point `i` to the next),
    /// if it is bent.
    pub fn bend(&self, i: usize) -> Option<Point> {
        self.bends
            .get(i)
            .copied()
            .flatten()
            .filter(|p| p.x.is_finite() && p.y.is_finite())
    }

    /// Where stretch `i` passes at `t` (0 at its start, 1 at its end).
    pub fn at(&self, i: usize, t: f64) -> Option<Point> {
        let (a, b) = (*self.points.get(i)?, *self.points.get(i + 1)?);
        Some(match self.bend(i) {
            Some(c) => {
                let s = 1.0 - t;
                Point::new(
                    s * s * a.x + 2.0 * s * t * c.x + t * t * b.x,
                    s * s * a.y + 2.0 * s * t * c.y + t * t * b.y,
                )
            }
            None => a.lerp(b, t),
        })
    }

    /// The control point that bends stretch `i` so it passes through `p`
    /// halfway along.
    pub fn bend_through(&self, i: usize, p: Point) -> Option<Point> {
        let (a, b) = (*self.points.get(i)?, *self.points.get(i + 1)?);
        let m = a.midpoint(b);
        Some(Point::new(2.0 * p.x - m.x, 2.0 * p.y - m.y))
    }

    /// The crease as a line of points, each bent stretch followed in
    /// [`CREASE_CURVE_STEPS`] pieces.
    pub fn line(&self) -> Vec<Point> {
        let mut out: Vec<Point> = Vec::with_capacity(self.points.len());
        for (i, p) in self.points.iter().enumerate() {
            if i > 0 && self.bend(i - 1).is_some() {
                for s in 1..CREASE_CURVE_STEPS {
                    if let Some(q) = self.at(i - 1, s as f64 / CREASE_CURVE_STEPS as f64) {
                        out.push(q);
                    }
                }
            }
            out.push(*p);
        }
        out
    }
}

/// A face of a cloth named by hand as a side of a box (see
/// [`crate::cloth_faces`]): `at`, a point inside the face, across and up
/// the frame's box (0 to 1), and its name. With two faces named or more,
/// the named ones are turned as on the box and a sticker folds from its own
/// face onto each one beside it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ClothFaceName {
    pub at: Point,
    pub name: FaceName,
}

/// The four corners of a face of a cloth put by hand (see
/// [`crate::cloth_faces`]): `at`, a point inside the face, and the corners,
/// all across and up the frame's box (0 to 1). The face's grid runs between
/// them, moved onto its outline, rather than between those it chooses on
/// its own; while the creases have moved away from them, they count for
/// nothing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ClothFaceCorners {
    pub at: Point,
    pub corners: [Point; 4],
}

/// An object on a cloth laid as its background: spread over the whole
/// cloth when it was made one, and printed on the net of the faces the
/// creases make, cut where the net is cut, as a sheet printed for a box.
/// Any other object is a sticker: it keeps its size and place and folds
/// from the face it lies on onto the faces beside it. `stretch` is how it
/// was spread (in the clip frame's own space), so as a sticker again it
/// goes back to the size it had.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ClothBackground {
    pub id: ShapeId,
    pub stretch: [f64; 6],
}
/// A wrinkle drawn on a cloth, as the folds of a flag in the wind: the
/// contents near its line are drawn in toward it, most on the line and
/// less further off, as cloth gathered there. Its points are given across
/// and up the frame's box (0 to 1); `width` is how far it reaches, a share
/// of the box's shorter side; `strength` how much it draws in (0 to
/// [`WRINKLE_MAX_STRENGTH`]). It fades out toward its two ends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClothWrinkle {
    pub points: Vec<Point>,
    pub width: f64,
    pub strength: f64,
}

/// The most a wrinkle draws in: below 1, so the contents never fold over
/// themselves across it.
pub const WRINKLE_MAX_STRENGTH: f64 = 0.9;
/// How far a new wrinkle reaches, a share of the box's shorter side.
pub const WRINKLE_WIDTH: f64 = 0.05;
/// How much a new wrinkle draws in.
pub const WRINKLE_STRENGTH: f64 = 0.6;

/// How far past its width a wrinkle still draws in: beyond, its pull is
/// below a thousandth and left out.
const WRINKLE_REACH: f64 = 3.0;

/// A wrinkle in the cloth's own space: its line, the points along it that
/// draw in, and how far it reaches.
struct Wrinkle {
    /// The line, smooth through the points drawn (what the canvas shows).
    pts: Vec<Point>,
    /// Points evenly along the line, each with its share of the pull (the
    /// length it stands for, less toward the ends, where it fades out).
    samples: Vec<(Point, f64)>,
    /// Where it draws in at all: the line's box grown by its reach.
    reach: Rect,
    width: f64,
    strength: f64,
    /// How far in from the cloth's edge, across and up its box (0 to 1),
    /// the wrinkle fades in: the edge itself is never moved.
    edge: (f64, f64),
}

/// 0 at 0, 1 from 1 on, smooth between.
fn smoothstep(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl Wrinkle {
    /// The wrinkle drawn through `pts` (at least two), `width` across and
    /// `strength`, on a cloth `size` wide and high along it.
    fn new(pts: &[Point], width: f64, strength: f64, size: (f64, f64)) -> Wrinkle {
        let pts = wrinkle_line(pts);
        let mut run = vec![0.0];
        let mut total = 0.0;
        for p in pts.windows(2) {
            total += (p[1] - p[0]).hypot();
            run.push(total);
        }
        // A point every few tenths of the width: the pulls of evenly spaced
        // points add up to a smooth pull toward the line, without the
        // creases a nearest point leaves where it jumps from one piece of
        // the line to another.
        let n = ((total / (width * 0.4)).ceil() as usize).clamp(1, 600);
        let step = total / n as f64;
        let mut samples = Vec::with_capacity(n);
        let mut i = 0;
        for k in 0..n {
            let s = (k as f64 + 0.5) * step;
            while i + 2 < run.len() && run[i + 1] < s {
                i += 1;
            }
            let (a, b) = (pts[i], pts[(i + 1).min(pts.len() - 1)]);
            let seg = run.get(i + 1).copied().unwrap_or(total) - run[i];
            let f = if seg > 1e-12 {
                ((s - run[i]) / seg).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let t = if total > 1e-12 { s / total } else { 0.5 };
            let fade = smoothstep(t / 0.2) * smoothstep((1.0 - t) / 0.2);
            if fade > 0.0 {
                samples.push((a.lerp(b, f), step * fade));
            }
        }
        let grow = width * WRINKLE_REACH;
        let reach = pts
            .iter()
            .fold(Rect::from_points(pts[0], pts[0]), |r, p| r.union_pt(*p))
            .inflate(grow, grow);
        let band = |side: f64| {
            if side > 1e-9 {
                (2.0 * width / side).clamp(0.01, 0.25)
            } else {
                0.25
            }
        };
        Wrinkle {
            pts,
            samples,
            reach,
            width,
            strength,
            edge: (band(size.0), band(size.1)),
        }
    }

    /// How far the wrinkle moves point `q` lying at `(u, v)` of the cloth:
    /// toward its line, by its strength there. Across a long straight line
    /// a point at distance d moves d * strength * exp(-d^2 / width^2), so
    /// below a strength of 1 none passes another. Nothing at the cloth's
    /// edge, which stays on the outline.
    fn pull(&self, q: Point, u: f64, v: f64) -> Vec2 {
        if !self.reach.contains(q) {
            return Vec2::ZERO;
        }
        let (bu, bv) = self.edge;
        let edge = smoothstep(u / bu)
            * smoothstep((1.0 - u) / bu)
            * smoothstep(v / bv)
            * smoothstep((1.0 - v) / bv);
        if edge <= 0.0 {
            return Vec2::ZERO;
        }
        let w2 = self.width * self.width;
        let far = w2 * WRINKLE_REACH * WRINKLE_REACH;
        let mut sum = Vec2::ZERO;
        for (s, share) in &self.samples {
            let d = *s - q;
            let d2 = d.hypot2();
            if d2 < far {
                sum += d * (share * (-d2 / w2).exp());
            }
        }
        // The pulls along a line add up to sqrt(pi) * width times the pull
        // of its nearest point.
        sum * (self.strength * edge / (std::f64::consts::PI.sqrt() * self.width))
    }
}

/// The line of a wrinkle drawn through `pts`: smooth through them
/// (Catmull-Rom), as a line of points.
fn wrinkle_line(pts: &[Point]) -> Vec<Point> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    const STEPS: usize = 8;
    let n = pts.len();
    let mut out = Vec::with_capacity((n - 1) * STEPS + 1);
    for i in 0..n - 1 {
        let (a, b) = (pts[i], pts[i + 1]);
        let before = if i == 0 { a } else { pts[i - 1] };
        let after = if i + 2 < n { pts[i + 2] } else { b };
        for k in 0..STEPS {
            let t = k as f64 / STEPS as f64;
            let v = catmull(
                before.to_vec2(),
                a.to_vec2(),
                b.to_vec2(),
                after.to_vec2(),
                t,
            );
            out.push(v.to_point());
        }
    }
    out.push(pts[n - 1]);
    out
}

/// Which net a point of a face is taken through: the cloth's own, the one
/// opened out from a face, or a sticker's (see [`Cloth::sticker_net`]).
#[derive(Clone, Copy)]
enum Via<'a> {
    Own,
    Root(usize),
    Net(&'a crate::cloth_faces::Net),
}

/// The cloth laid over one outline.
pub struct Cloth {
    /// The outline's box: the contents are placed in it.
    pub bounds: Rect,
    pub cols: u8,
    pub rows: u8,
    /// The cloth's four corners on the outline: bottom-left, bottom-right,
    /// top-right, top-left of the contents.
    pub corners: [Point; 4],
    /// Whether the corners were put by hand.
    pub corners_by_hand: bool,
    /// The outline and its four corners: where the outline alone takes a
    /// point of the unit square.
    patch: Patch,
    /// The pull of each grid point (empty: none), row by row.
    moves: Vec<Vec2>,
    /// The faces between the creases, when a crease splits the cloth.
    faces: Option<Faces>,
    /// Every crease given, on the page, kept or not.
    given_creases: Vec<Vec<Point>>,
    /// Which of the creases given split the cloth.
    creases_kept: Vec<bool>,
    /// The wrinkles drawn on it.
    wrinkles: Vec<Wrinkle>,
    /// Lines of points worked out for the canvas, kept: the grid's lines
    /// at a number of steps, a fine grid of points (see [`Cloth::lines`]).
    kept_lines: std::sync::Mutex<Vec<(LinesKey, Lines)>>,
}

/// Lines of points, shared with the one who asked for them.
type Lines = std::sync::Arc<Vec<Vec<Point>>>;

/// Which lines of points: the grid's at so many steps a cell, or a grid
/// of so many points across and up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinesKey {
    Grid(usize),
    Points(usize, usize),
}

impl Cloth {
    /// The cloth over the closed `outline` (its largest closed part, of
    /// any number of nodes) with `cols` x `rows` cells and the pulls
    /// `moves` (any other count of pulls is read as none). `corners`: the
    /// corners put by hand, each given across and up the outline's box (0
    /// to 1) and taken onto the outline's nearest point; None, or any not
    /// finite: chosen on their own (see
    /// [`crate::cloth_outline::Ring::auto_corners`]). None when the outline
    /// has no closed part with an area.
    pub fn new(
        outline: &BezPath,
        cols: u8,
        rows: u8,
        moves: &[Vec2],
        corners: Option<&[Point; 4]>,
    ) -> Option<Cloth> {
        let (cols, rows) = (clamp_cells(cols), clamp_cells(rows));
        let ring = Ring::new(outline)?;
        let bounds = outline.bounding_box();
        let by_hand = corners.filter(|c| c.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
        // Spread along each side by length, as cloth lies: by segment, a
        // short curl in a long side would take as much of the contents as
        // the rest of it.
        let s = match by_hand {
            Some(c) => ring.corners_near(&c.map(|p| from_unit(bounds, p))),
            None => ring.auto_corners(),
        };
        let patch = Patch::new(ring, s);
        let moves = if moves_fit(moves, cols, rows) {
            moves.to_vec()
        } else {
            Vec::new()
        };
        Some(Cloth {
            bounds,
            cols,
            rows,
            corners: patch.corners(),
            corners_by_hand: by_hand.is_some(),
            patch,
            moves,
            faces: None,
            given_creases: Vec::new(),
            creases_kept: Vec::new(),
            wrinkles: Vec::new(),
            kept_lines: std::sync::Mutex::new(Vec::new()),
        })
    }

    /// The lines `key` names, worked out once for this cloth and kept (a
    /// few: the canvas asks for them on every frame, at one or two zooms).
    fn lines(
        &self,
        key: LinesKey,
        work: impl FnOnce() -> Vec<Vec<Point>>,
    ) -> std::sync::Arc<Vec<Vec<Point>>> {
        if let Ok(kept) = self.kept_lines.lock() {
            if let Some((_, l)) = kept.iter().find(|(k, _)| *k == key) {
                return l.clone();
            }
        }
        let lines = std::sync::Arc::new(work());
        if let Ok(mut kept) = self.kept_lines.lock() {
            if kept.len() >= 4 {
                kept.remove(0);
            }
            kept.push((key, lines.clone()));
        }
        lines
    }

    /// Where the cloth takes a grid of `across` + 1 by `up` + 1 points
    /// evenly over its box, row by row from the bottom (kept).
    pub fn points_over(&self, across: usize, up: usize) -> std::sync::Arc<Vec<Vec<Point>>> {
        let (nx, ny) = (across.max(1), up.max(1));
        self.lines(LinesKey::Points(nx, ny), || {
            (0..=ny)
                .map(|j| {
                    let v = j as f64 / ny as f64;
                    (0..=nx)
                        .map(|i| self.point(self.at_unit(i as f64 / nx as f64, v)))
                        .collect()
                })
                .collect()
        })
    }

    /// The cloth split into faces by `creases` (see [`ClothCrease`]); the
    /// points that are not finite are left out.
    pub fn with_creases(self, creases: &[ClothCrease]) -> Cloth {
        self.with_named_creases(creases, &[], &[])
    }

    /// [`Cloth::with_creases`], with faces named by hand (see
    /// [`ClothFaceName`]) and faces' corners put by hand (see
    /// [`ClothFaceCorners`]).
    pub fn with_named_creases(
        mut self,
        creases: &[ClothCrease],
        names: &[ClothFaceName],
        face_corners: &[ClothFaceCorners],
    ) -> Cloth {
        let b = self.bounds;
        self.given_creases = creases
            .iter()
            .map(|c| {
                c.line()
                    .iter()
                    .filter(|p| p.x.is_finite() && p.y.is_finite())
                    .map(|p| from_unit(b, *p))
                    .collect()
            })
            .collect();
        // Corners put by hand move the corners of the faces they lie on.
        let by_hand: Vec<Point> = if self.corners_by_hand {
            self.corners.to_vec()
        } else {
            Vec::new()
        };
        let names: Vec<(Point, FaceName)> = names
            .iter()
            .filter(|n| n.at.x.is_finite() && n.at.y.is_finite())
            .map(|n| (from_unit(b, n.at), n.name))
            .collect();
        let fixed: Vec<(Point, [Point; 4])> = face_corners
            .iter()
            .map(|f| (from_unit(b, f.at), f.corners.map(|p| from_unit(b, p))))
            .collect();
        let faces = Faces::named(
            self.patch.ring(),
            &self.given_creases,
            &by_hand,
            &names,
            &fixed,
        );
        self.creases_kept = (0..creases.len())
            .map(|k| faces.as_ref().is_some_and(|f| f.is_kept(k)))
            .collect();
        // A net folded over itself (a box half drawn) would draw faces on
        // top of each other, torn: the cloth lies as with no creases until
        // the creases open into a net that lies flat.
        self.faces = faces.filter(|f| !f.tangled());
        self
    }

    /// Every crease given, on the page, in the order given.
    pub fn crease_lines(&self) -> &[Vec<Point>] {
        &self.given_creases
    }

    /// Whether crease `k` of those given splits the cloth (it meets the
    /// outline or another crease at both ends).
    pub fn crease_is_kept(&self, k: usize) -> bool {
        self.creases_kept.get(k).copied().unwrap_or(false)
    }

    /// The name face `k` was given by hand, if any.
    pub fn face_name(&self, k: usize) -> Option<FaceName> {
        self.faces.as_ref().and_then(|f| f.name(k))
    }

    /// Names the faces might have as a box's sides, for the faces with
    /// none yet (see [`Faces::guessed_names`]); one a face.
    pub fn face_guesses(&self) -> Vec<Option<FaceName>> {
        self.faces
            .as_ref()
            .map(|f| f.guessed_names())
            .unwrap_or_default()
    }

    /// A point well inside face `k`, in the frame's space.
    pub fn face_middle(&self, k: usize) -> Option<Point> {
        self.faces.as_ref().and_then(|f| f.middle(k))
    }

    /// The face that point `p` of the frame's space lies on, if any.
    pub fn face_at(&self, p: Point) -> Option<usize> {
        self.faces.as_ref().and_then(|f| f.seen_on(p))
    }

    /// The four corners of each face between the creases (none without
    /// creases).
    pub fn face_corners(&self) -> Vec<[Point; 4]> {
        self.faces.as_ref().map(|f| f.corners()).unwrap_or_default()
    }

    /// The cloth with `wrinkles` drawn on it (see [`ClothWrinkle`]); one of
    /// fewer than two finite points, or no width, is left out.
    pub fn with_wrinkles(mut self, wrinkles: &[ClothWrinkle]) -> Cloth {
        let b = self.bounds;
        let side = b.width().min(b.height());
        let size = self.size();
        self.wrinkles = wrinkles
            .iter()
            .filter_map(|w| {
                let pts: Vec<Point> = w
                    .points
                    .iter()
                    .filter(|p| p.x.is_finite() && p.y.is_finite())
                    .map(|p| from_unit(b, *p))
                    .collect();
                let width = w.width * side;
                let ok =
                    pts.len() >= 2 && width.is_finite() && width > 1e-9 && w.strength.is_finite();
                ok.then(|| {
                    Wrinkle::new(
                        &pts,
                        width,
                        w.strength.clamp(0.0, WRINKLE_MAX_STRENGTH),
                        size,
                    )
                })
            })
            .collect();
        self
    }

    /// The wrinkles drawn on the cloth, each as the line it draws in to.
    pub fn wrinkle_lines(&self) -> Vec<Vec<Point>> {
        self.wrinkles.iter().map(|w| w.pts.clone()).collect()
    }

    /// How wide and how tall the cloth is, measured along it: the mean of
    /// its bottom and top sides, and of its left and right ones.
    pub fn size(&self) -> (f64, f64) {
        if let Some(f) = &self.faces {
            return f.size();
        }
        let [b, r, t, l] = self.patch.side_lengths();
        ((b + t) / 2.0, (l + r) / 2.0)
    }

    /// Where the outline alone, with no pulls, takes point `p` of the
    /// outline's box.
    /// On face `face` between the creases, when given (see
    /// [`Faces::at_on`]).
    fn map(&self, p: Point, face: Option<(usize, Via)>) -> Point {
        let b = self.bounds;
        let (u, v) = ((p.x - b.x0) / b.width(), (p.y - b.y0) / b.height());
        if let Some(f) = &self.faces {
            return match face {
                Some((k, Via::Own)) => f.at_on(k, u, v),
                Some((k, Via::Root(root))) => f.at_from(root, k, u, v),
                Some((k, Via::Net(net))) => f.at_through(net, k, u, v),
                None => f.at(u, v),
            };
        }
        self.patch.at(u, v)
    }

    /// The point of the outline's box at `(u, v)` (0 to 1 across and up).
    fn at_unit(&self, u: f64, v: f64) -> Point {
        let b = self.bounds;
        Point::new(b.x0 + b.width() * u, b.y0 + b.height() * v)
    }

    /// Where the cloth takes point `p` of the outline's box.
    pub fn point(&self, p: Point) -> Point {
        self.point_with(p, None)
    }

    /// How many faces the creases split the cloth into (none without).
    pub fn faces(&self) -> usize {
        self.faces.as_ref().map(|f| f.len()).unwrap_or(0)
    }

    /// Where each face's flat box lies in the net (see
    /// [`Faces::net_boxes`]); none without creases.
    pub fn face_net_boxes(&self) -> Vec<[Point; 4]> {
        self.faces
            .as_ref()
            .map(|f| f.net_boxes())
            .unwrap_or_default()
    }

    /// The outline of face `k` between the creases, anticlockwise.
    pub fn face_outline(&self, k: usize) -> &[Point] {
        self.faces.as_ref().map(|f| f.outline(k)).unwrap_or(&[])
    }

    /// Where face `k` between the creases takes point `p` of the outline's
    /// box: on it where the net puts `p` on that face, just past its edge
    /// where the net puts it beside the face.
    pub fn point_on(&self, k: usize, p: Point) -> Point {
        self.point_with(p, Some((k, Via::Own)))
    }

    /// [`Cloth::point_on`] with the net opened out from face `root`
    /// (see [`Faces::at_from`]): for what lies mostly on that face.
    pub fn point_on_from(&self, root: usize, k: usize, p: Point) -> Point {
        self.point_with(p, Some((k, Via::Root(root))))
    }

    /// The net a sticker on face `root` seen over box `seen` (in the
    /// outline's box) folds over (see [`Faces::sticker_net`]); none
    /// without faces.
    pub fn sticker_net(&self, root: usize, seen: Rect) -> Option<crate::cloth_faces::Net> {
        let f = self.faces.as_ref()?;
        Some(f.sticker_net(
            root,
            Point::new(seen.x0, seen.y0),
            Point::new(seen.x1, seen.y1),
        ))
    }

    /// [`Cloth::point_on`] over net `net` (see [`Cloth::sticker_net`]).
    pub fn point_on_net(&self, net: &crate::cloth_faces::Net, k: usize, p: Point) -> Point {
        self.point_with(p, Some((k, Via::Net(net))))
    }

    /// [`Cloth::reaches_face`] over net `net` (see [`Cloth::sticker_net`]).
    pub fn reaches_face_on(&self, r: Rect, k: usize, net: &crate::cloth_faces::Net) -> bool {
        let Some(f) = &self.faces else {
            return true;
        };
        let b = self.bounds;
        if b.width() < 1e-12 || b.height() < 1e-12 {
            return true;
        }
        let unit = |x: f64, y: f64| Point::new((x - b.x0) / b.width(), (y - b.y0) / b.height());
        f.reaches_through(unit(r.x0, r.y0), unit(r.x1, r.y1), k, net, 0.02)
    }

    /// The face the box `r` (in the outline's box) lies on most in the
    /// net, and on how many faces a twentieth of it or more lies.
    pub fn home_of(&self, r: Rect) -> (usize, usize) {
        let Some(f) = &self.faces else {
            return (0, 0);
        };
        let b = self.bounds;
        if b.width() < 1e-12 || b.height() < 1e-12 {
            return (0, 0);
        }
        let unit = |x: f64, y: f64| Point::new((x - b.x0) / b.width(), (y - b.y0) / b.height());
        let (lo, hi) = (unit(r.x0, r.y0), unit(r.x1, r.y1));
        let many = f.shares(lo, hi).iter().filter(|s| **s >= 0.05).count();
        (f.home(lo, hi), many)
    }

    /// Whether any of the box `r` (in the outline's box) lands on face `k`,
    /// with the net opened out from face `root` when given: when not, face
    /// `k` need not show it at all.
    pub fn reaches_face(&self, r: Rect, k: usize, root: Option<usize>) -> bool {
        let Some(f) = &self.faces else {
            return true;
        };
        let b = self.bounds;
        if b.width() < 1e-12 || b.height() < 1e-12 {
            return true;
        }
        let unit = |x: f64, y: f64| Point::new((x - b.x0) / b.width(), (y - b.y0) / b.height());
        f.reaches(unit(r.x0, r.y0), unit(r.x1, r.y1), k, root, 0.02)
    }

    /// Whether the box `r` (in the outline's box) is no wider and no
    /// taller in the net than the flat box of face `k`: small enough to be
    /// a sticker on it rather than part of what is printed on the net.
    pub fn fits_face(&self, r: Rect, k: usize) -> bool {
        let b = self.bounds;
        let Some(c) = self.face_net_boxes().get(k).copied() else {
            return true;
        };
        if b.width() < 1e-12 || b.height() < 1e-12 {
            return true;
        }
        let (mut lo, mut hi) = (
            Point::new(f64::MAX, f64::MAX),
            Point::new(f64::MIN, f64::MIN),
        );
        for p in c {
            lo = Point::new(lo.x.min(p.x), lo.y.min(p.y));
            hi = Point::new(hi.x.max(p.x), hi.y.max(p.y));
        }
        // A little over the face still counts, as a sticker drawn up to
        // its edges is rarely drawn exactly to them.
        let slack = 1.1;
        r.width() / b.width() <= (hi.x - lo.x) * slack
            && r.height() / b.height() <= (hi.y - lo.y) * slack
    }

    /// How a sticker whose middle is at `c` (in the outline's box, where
    /// it is seen before the cloth bends it) is laid: the face it lies on
    /// there, and the shift taking it to the point of the net that face
    /// shows at that place. The contents are spread over the net, whose
    /// faces lie elsewhere than on the cloth as seen (a corner of a box
    /// seen is a gap of its net): a sticker is put where it is seen
    /// instead, and printed on the face as it is, so it slants with the
    /// face as anything printed on it does. None without faces, or off
    /// them.
    pub fn sticker_place(&self, c: Point) -> Option<(usize, Affine)> {
        let f = self.faces.as_ref()?;
        let (home, unit) = f.unit_of(c)?;
        let shift = self.at_unit(unit.x, unit.y) - c;
        (shift.x.is_finite() && shift.y.is_finite()).then(|| (home, Affine::translate(shift)))
    }

    fn point_with(&self, p: Point, face: Option<(usize, Via)>) -> Point {
        let b = self.bounds;
        if b.width() < 1e-12 || b.height() < 1e-12 {
            return p;
        }
        let u = ((p.x - b.x0) / b.width()).clamp(0.0, 1.0);
        let v = ((p.y - b.y0) / b.height()).clamp(0.0, 1.0);
        let q = self.map(p, face) + self.pull(u, v);
        q + self
            .wrinkles
            .iter()
            .map(|w| w.pull(q, u, v))
            .fold(Vec2::ZERO, |a, b| a + b)
    }

    /// The pull at `(u, v)`: the grid points' pulls spread smoothly
    /// between them (a Catmull-Rom spline each way), none at the edge.
    fn pull(&self, u: f64, v: f64) -> Vec2 {
        if self.moves.is_empty() {
            return Vec2::ZERO;
        }
        let (nc, nr) = (self.cols as i64, self.rows as i64);
        let at = |c: i64, r: i64| -> Vec2 {
            let (c, r) = (c.clamp(0, nc), r.clamp(0, nr));
            if c == 0 || r == 0 || c == nc || r == nr {
                return Vec2::ZERO;
            }
            self.moves
                .get(r as usize * (nc as usize + 1) + c as usize)
                .copied()
                .filter(|m| m.x.is_finite() && m.y.is_finite())
                .unwrap_or(Vec2::ZERO)
        };
        let x = u * nc as f64;
        let y = v * nr as f64;
        let ci = (x.floor() as i64).clamp(0, nc - 1);
        let ri = (y.floor() as i64).clamp(0, nr - 1);
        let (s, t) = (x - ci as f64, y - ri as f64);
        let row = |r: i64| catmull(at(ci - 1, r), at(ci, r), at(ci + 1, r), at(ci + 2, r), s);
        catmull(row(ri - 1), row(ri), row(ri + 1), row(ri + 2), t)
    }

    /// Where each grid point lies on the cloth, row by row from the first
    /// corner: what the canvas draws and the grid's points are dragged by.
    pub fn grid(&self) -> Vec<Point> {
        let mut out = Vec::with_capacity(grid_len(self.cols, self.rows));
        for r in 0..=self.rows {
            for c in 0..=self.cols {
                let p = self.at_unit(c as f64 / self.cols as f64, r as f64 / self.rows as f64);
                out.push(self.point(p));
            }
        }
        out
    }

    /// The cloth's grid lines on the page, each line through `steps`
    /// points a cell so it follows the bends: rows first, then columns.
    pub fn grid_lines(&self, steps: usize) -> std::sync::Arc<Vec<Vec<Point>>> {
        let steps = steps.max(1);
        self.lines(LinesKey::Grid(steps), || self.grid_lines_now(steps))
    }

    fn grid_lines_now(&self, steps: usize) -> Vec<Vec<Point>> {
        let mut out = Vec::new();
        for r in 0..=self.rows {
            let v = r as f64 / self.rows as f64;
            let n = self.cols as usize * steps;
            out.push(
                (0..=n)
                    .map(|k| self.point(self.at_unit(k as f64 / n as f64, v)))
                    .collect(),
            );
        }
        for c in 0..=self.cols {
            let u = c as f64 / self.cols as f64;
            let n = self.rows as usize * steps;
            out.push(
                (0..=n)
                    .map(|k| self.point(self.at_unit(u, k as f64 / n as f64)))
                    .collect(),
            );
        }
        out
    }
}

fn catmull(a: Vec2, b: Vec2, c: Vec2, d: Vec2, t: f64) -> Vec2 {
    let t2 = t * t;
    let t3 = t2 * t;
    (b * 2.0
        + (c - a) * t
        + (a * 2.0 - b * 5.0 + c * 4.0 - d) * t2
        + (b * 3.0 - a - c * 3.0 + d) * t3)
        * 0.5
}

/// Columns or rows held between [`MIN_CELLS`] and [`MAX_CELLS`].
pub fn clamp_cells(n: u8) -> u8 {
    n.clamp(MIN_CELLS, MAX_CELLS)
}

/// How many grid points a grid of `cols` x `rows` cells has.
pub fn grid_len(cols: u8, rows: u8) -> usize {
    (cols as usize + 1) * (rows as usize + 1)
}

/// The pulls hold one per grid point.
pub fn moves_fit(moves: &[Vec2], cols: u8, rows: u8) -> bool {
    moves.len() == grid_len(cols, rows)
}

/// The pulls of a grid of `cols` x `rows` cells carried over to a grid of
/// `new_cols` x `new_rows`: each new point takes the pull the old grid
/// spreads to its place, so making the grid finer or coarser keeps the
/// shape the hand gave the cloth (as near as the new grid can hold it).
pub fn resample_moves(moves: &[Vec2], cols: u8, rows: u8, new_cols: u8, new_rows: u8) -> Vec<Vec2> {
    let (new_cols, new_rows) = (clamp_cells(new_cols), clamp_cells(new_rows));
    if !moves_fit(moves, cols, rows) || moves.iter().all(|m| *m == Vec2::ZERO) {
        return Vec::new();
    }
    // A unit square as the outline: the pulls alone are read.
    let square = Rect::new(0.0, 0.0, 1.0, 1.0).to_path(1e-6);
    let Some(old) = Cloth::new(&square, cols, rows, moves, None) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(grid_len(new_cols, new_rows));
    for r in 0..=new_rows {
        for c in 0..=new_cols {
            out.push(old.pull(c as f64 / new_cols as f64, r as f64 / new_rows as f64));
        }
    }
    out
}

/// The outline of a clip frame's frame in the clip frame's own space, as
/// its live effects draw it (rounded corners included). None for any
/// other kind of object.
pub fn frame_outline(clip: &Shape) -> Option<BezPath> {
    let ShapeKind::ClipFrame { frame, .. } = &clip.kind else {
        return None;
    };
    let drawn = crate::live::evaluate(frame).main;
    let path = drawn.page_path();
    (!path.elements().is_empty()).then_some(path)
}

/// What a cloth is worked out from: the frame's outline and the effect's
/// settings.
type KeptKey = (
    Vec<crate::geometry::PathEl>,
    u8,
    u8,
    Vec<Vec2>,
    Option<[Point; 4]>,
    Vec<ClothWrinkle>,
    Vec<ClothCrease>,
    Vec<ClothFaceName>,
    Vec<ClothFaceCorners>,
);

/// The latest cloths worked out. A frame asks for the same cloth many
/// times: to draw its grid and handles, to find what is under the
/// pointer, to lay the contents; it is worked out once.
static KEPT: std::sync::Mutex<Vec<(KeptKey, std::sync::Arc<Cloth>)>> =
    std::sync::Mutex::new(Vec::new());
/// How many cloths are kept.
const KEPT_MEMORY: usize = 8;

/// The cloth of a clip frame with the Cloth effect's settings (kept: see
/// [`KEPT`]).
#[allow(clippy::too_many_arguments)]
pub fn of_clip_frame(
    clip: &Shape,
    cols: u8,
    rows: u8,
    moves: &[Vec2],
    corners: Option<&[Point; 4]>,
    wrinkles: &[ClothWrinkle],
    creases: &[ClothCrease],
    names: &[ClothFaceName],
    face_corners: &[ClothFaceCorners],
) -> Option<std::sync::Arc<Cloth>> {
    let outline = frame_outline(clip)?;
    let same = |k: &KeptKey| {
        k.1 == cols
            && k.2 == rows
            && k.4.as_ref() == corners
            && k.3 == moves
            && k.5 == wrinkles
            && k.6 == creases
            && k.7 == names
            && k.8 == face_corners
            && k.0 == outline.elements()
    };
    if let Ok(kept) = KEPT.lock() {
        if let Some((_, c)) = kept.iter().rev().find(|(k, _)| same(k)) {
            return Some(c.clone());
        }
    }
    let cloth = Cloth::new(&outline, cols, rows, moves, corners)?;
    let cloth = if creases.is_empty() {
        cloth
    } else {
        cloth.with_named_creases(creases, names, face_corners)
    };
    let cloth = std::sync::Arc::new(if wrinkles.is_empty() {
        cloth
    } else {
        cloth.with_wrinkles(wrinkles)
    });
    if let Ok(mut kept) = KEPT.lock() {
        if kept.len() >= KEPT_MEMORY {
            kept.remove(0);
        }
        let key = (
            outline.elements().to_vec(),
            cols,
            rows,
            moves.to_vec(),
            corners.copied(),
            wrinkles.to_vec(),
            creases.to_vec(),
            names.to_vec(),
            face_corners.to_vec(),
        );
        kept.push((key, cloth.clone()));
    }
    Some(cloth)
}

/// The Cloth effect on `main`, a clip frame: its contents laid onto the
/// cloth of its frame's outline, pictures too. The frame itself stays as
/// it is. Anything else is left as it is.
#[allow(clippy::too_many_arguments)]
pub fn lay_contents(
    main: &mut Shape,
    cols: u8,
    rows: u8,
    moves: &[Vec2],
    corners: Option<&[Point; 4]>,
    wrinkles: &[ClothWrinkle],
    creases: &[ClothCrease],
    names: &[ClothFaceName],
    face_corners: &[ClothFaceCorners],
    backgrounds: &[ClothBackground],
) {
    let Some(cloth) = of_clip_frame(
        main,
        cols,
        rows,
        moves,
        corners,
        wrinkles,
        creases,
        names,
        face_corners,
    ) else {
        return;
    };
    // The frame's box is laid over the cloth: the contents keep the size
    // and place they have in it (scaling one of them scales it on the
    // cloth too); Fit Contents is what lays them corner to corner.
    let b = cloth.bounds;
    // Names the cloth for the pictures bent on it: the same cloth, the
    // same key, so a picture moved or another object changed is not bent
    // again from the start when the cloth is as it was.
    let key = {
        use crate::geometry::PathEl;
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        "cloth".hash(&mut h);
        (cloth.cols, cloth.rows).hash(&mut h);
        for v in [b.x0, b.y0, b.x1, b.y1] {
            v.to_bits().hash(&mut h);
        }
        if let Some(o) = frame_outline(main) {
            for el in o.elements() {
                let pts: &[Point] = match el {
                    PathEl::MoveTo(p) | PathEl::LineTo(p) => std::slice::from_ref(p),
                    PathEl::QuadTo(a, p) => &[*a, *p],
                    PathEl::CurveTo(a, c, p) => &[*a, *c, *p],
                    PathEl::ClosePath => &[],
                };
                pts.len().hash(&mut h);
                for p in pts {
                    (p.x.to_bits(), p.y.to_bits()).hash(&mut h);
                }
            }
        }
        for m in &cloth.moves {
            (m.x.to_bits(), m.y.to_bits()).hash(&mut h);
        }
        for c in cloth.corners {
            (c.x.to_bits(), c.y.to_bits()).hash(&mut h);
        }
        for c in &cloth.given_creases {
            c.len().hash(&mut h);
            for p in c {
                (p.x.to_bits(), p.y.to_bits()).hash(&mut h);
            }
        }
        for n in names {
            (n.at.x.to_bits(), n.at.y.to_bits(), n.name).hash(&mut h);
        }
        for f in face_corners {
            for p in std::iter::once(f.at).chain(f.corners) {
                (p.x.to_bits(), p.y.to_bits()).hash(&mut h);
            }
        }
        for w in &cloth.wrinkles {
            (w.width.to_bits(), w.strength.to_bits()).hash(&mut h);
            for c in &w.pts {
                (c.x.to_bits(), c.y.to_bits()).hash(&mut h);
            }
        }
        h.finish()
    };
    let id = main.id;
    let page = main.transform;
    let ShapeKind::ClipFrame { contents, .. } = &mut main.kind else {
        return;
    };
    // What the contents' own effects make is bent with them, the same on
    // every face (see [`crate::live::baked_for_warp`]).
    for c in contents.iter_mut() {
        *c = crate::live::baked_for_warp(c);
    }
    // Split by creases: each face shows the contents cut to its outline.
    // A background is printed on the box's net, so what the net puts
    // between its faces is hidden as on a box opened flat; a sticker folds
    // from the face it lies on onto the faces beside it (see
    // [`lay_part`]). Each part is a clip frame of its own carrying the
    // cloth's id (see [`face_parts`]).
    if cloth.faces() > 0 {
        let bg: Vec<ShapeId> = backgrounds.iter().map(|g| g.id).collect();
        let lay = Lay {
            cloth: &cloth,
            key,
            b,
            bg: &bg,
            page,
        };
        let flat = std::mem::take(contents);
        for k in 0..cloth.faces() {
            // Only what lands on the face is laid on it and kept.
            let mut part: Vec<Shape> = flat.clone();
            part.retain_mut(|c| lay_part(c, Affine::IDENTITY, &lay, k));
            let mut path = BezPath::new();
            for (i, p) in cloth.face_outline(k).iter().enumerate() {
                if i == 0 {
                    path.move_to(*p);
                } else {
                    path.line_to(*p);
                }
            }
            path.close_path();
            let mut frame = Shape::new(id, ShapeKind::Path { path, closed: true });
            frame.fill = crate::style::Fill::None;
            frame.stroke = None;
            let mut face = Shape::new(
                id,
                ShapeKind::ClipFrame {
                    frame: Box::new(frame),
                    contents: part,
                },
            );
            face.fill = crate::style::Fill::None;
            face.stroke = None;
            contents.push(face);
        }
        return;
    }
    let map = |p: Point| cloth.point(p);
    let seen = Some(b);
    for c in contents.iter_mut() {
        crate::live::warp_pictures(c, Some(Affine::IDENTITY), &|pic, m| {
            crate::bitmap_warp::bend_seen(pic, m, key, seen, &map)
        });
        crate::live::reshape_painted(
            c,
            Affine::IDENTITY,
            b,
            &|p, b| bend_path(p, b, &map),
            &|s, t, before| carry_paint(s, t, before, &map, None, page),
        );
    }
    contents.retain_mut(|c| !bent_away(c));
}

/// `path` bent by `map` (see [`crate::live::warp`]), without its closed
/// parts that had an area and came out with none: what lies past the edge
/// of a face, or of the cloth, is gathered onto that edge, where it shows
/// nothing. Left in, a line of text running on over a crease kept every
/// letter of the other face as a flat line on the crease, one over the
/// other, and joining them to save the drawing as `.cdr` cut them into
/// over a million pieces and did not end.
fn bend_path(path: &BezPath, b: Rect, map: &dyn Fn(Point) -> Point) -> BezPath {
    use crate::geometry::PathEl;
    let whole = crate::live::warp(path, b, map);
    let parts = |p: &BezPath| -> Vec<BezPath> {
        let mut out: Vec<BezPath> = Vec::new();
        for el in p.elements() {
            if matches!(el, PathEl::MoveTo(_)) || out.is_empty() {
                out.push(BezPath::new());
            }
            if let Some(last) = out.last_mut() {
                last.push(*el);
            }
        }
        out
    };
    let (before, after) = (parts(path), parts(&whole));
    if before.len() != after.len() {
        return whole;
    }
    // How thick a part is on average: its area over its size.
    let thick = |p: &BezPath| {
        let size = p.bounding_box();
        p.area().abs() / size.width().max(size.height()).max(1e-9)
    };
    // Gathered on a bent edge a part keeps a trace of area, between the
    // edge and the pieces it is drawn in there, which lie this near it.
    let flat = (b.width().max(b.height()) * FLAT_PART).min(0.02);
    let closed = |p: &BezPath| matches!(p.elements().last(), Some(PathEl::ClosePath));
    let mut out = BezPath::new();
    for (from, to) in before.iter().zip(&after) {
        let (was, is) = (thick(from), thick(to));
        // A hairline keeps its thickness, and stays.
        if closed(from) && is < flat && is < was * 0.01 {
            continue;
        }
        out.extend(to.elements().iter().copied());
    }
    out
}

/// Thinner than this share of the frame's size, a closed part that had
/// more is gathered on an edge (twice what [`crate::live::warp`] lets a
/// piece lie off its curve).
const FLAT_PART: f64 = 2e-5;

/// Whether nothing of `s`, just bent, is left to show (see [`bend_path`]);
/// what a group in it has left of no object is taken out of it.
fn bent_away(s: &mut Shape) -> bool {
    match &mut s.kind {
        ShapeKind::Path { path, .. } => path.elements().is_empty(),
        ShapeKind::Group { children } => {
            children.retain_mut(|c| !bent_away(c));
            children.is_empty()
        }
        ShapeKind::ClipFrame { frame, contents } => {
            contents.retain_mut(|c| !bent_away(c));
            bent_away(frame)
        }
        _ => false,
    }
}

/// What laying the contents on the faces of a cloth split by creases
/// goes by: the cloth, the key naming its shape for the pictures bent on
/// it, its box, the backgrounds' ids and the clip frame's transform.
struct Lay<'a> {
    cloth: &'a Cloth,
    key: u64,
    b: Rect,
    bg: &'a [ShapeId],
    page: Affine,
}

/// The fill of `s`, an object just bent by `map` (from the space its
/// transform `t` maps into, where its box was `before`), carried along
/// with it: a fountain fill or a gradient transparency runs on over the
/// bend, a mesh fill's nodes and a pattern's tiles go with the outline. Each is carried by the
/// turn, slant and scale nearest to `map` over the object, where it lands
/// inside `face` (a face's outline) when given: a fill placed on its
/// object's box started again on each face of a fold. `page` maps that
/// space to the page, where the fills are placed.
fn carry_paint(
    s: &mut Shape,
    t: Affine,
    before: Rect,
    map: &dyn Fn(Point) -> Point,
    face: Option<&[Point]>,
    page: Affine,
) {
    use crate::live::Effect;
    use crate::style::Fill;
    let mask = |e: &Effect| {
        matches!(
            e,
            Effect::Transparency {
                mask: Fill::Fountain(_),
                ..
            }
        )
    };
    if !matches!(s.fill, Fill::Fountain(_) | Fill::Mesh(_) | Fill::Pattern(_))
        && !s.effects.iter().any(mask)
    {
        return;
    }
    if matches!(&s.kind, ShapeKind::Path { path, .. } if path.elements().is_empty()) {
        return;
    }
    let Some(a) = nearest_affine(before, map, face) else {
        return;
    };
    let after = (t * s.local_path()).bounding_box();
    let (b0, b1) = (
        page.transform_rect_bbox(before),
        page.transform_rect_bbox(after),
    );
    let on_page = page * a * page.inverse();
    match &mut s.fill {
        Fill::Fountain(f) => f.carry_warped(on_page, b0, b1),
        Fill::Mesh(m) if t.determinant().abs() > 1e-12 => *m = m.transformed(t.inverse() * a * t),
        // Tiles placed on the object go with its own space, the others
        // with the page.
        Fill::Pattern(p) => {
            if !p.placement().transform_with_object {
                p.carry_warped(on_page);
            } else if t.determinant().abs() > 1e-12 {
                p.carry_warped(t.inverse() * a * t);
            }
        }
        _ => {}
    }
    for e in s.effects.iter_mut() {
        if let Effect::Transparency {
            mask: Fill::Fountain(f),
            ..
        } = e
        {
            f.carry_warped(on_page, b0, b1);
        }
    }
}

/// The affine map nearest (least squares) to `map` over the box `r`, from
/// a grid of its points, those `map` takes inside `face` alone when given;
/// None when too few land there to tell.
fn nearest_affine(r: Rect, map: &dyn Fn(Point) -> Point, face: Option<&[Point]>) -> Option<Affine> {
    const N: usize = 7;
    // Sums for the normal equations of x' and y' over (x, y, 1).
    let mut m = [[0.0f64; 3]; 3];
    let (mut rx, mut ry) = ([0.0f64; 3], [0.0f64; 3]);
    let mut n = 0;
    for i in 0..N {
        for j in 0..N {
            let p = Point::new(
                r.x0 + r.width() * i as f64 / (N - 1) as f64,
                r.y0 + r.height() * j as f64 / (N - 1) as f64,
            );
            let q = map(p);
            if !(q.x.is_finite() && q.y.is_finite()) || face.is_some_and(|f| !inside(f, q)) {
                continue;
            }
            let v = [p.x, p.y, 1.0];
            for a in 0..3 {
                for c in 0..3 {
                    m[a][c] += v[a] * v[c];
                }
                rx[a] += v[a] * q.x;
                ry[a] += v[a] * q.y;
            }
            n += 1;
        }
    }
    if n < 3 {
        return None;
    }
    let det3 = |m: &[[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det3(&m);
    if d.abs() < 1e-12 * (1.0 + m[2][2]).powi(3) {
        return None;
    }
    // Cramer's rule for each of x' and y'.
    let solve = |rhs: [f64; 3]| -> [f64; 3] {
        let mut out = [0.0; 3];
        for (c, o) in out.iter_mut().enumerate() {
            let mut k = m;
            for (row, v) in k.iter_mut().zip(rhs) {
                row[c] = v;
            }
            *o = det3(&k) / d;
        }
        out
    };
    let (x, y) = (solve(rx), solve(ry));
    let a = Affine::new([x[0], y[0], x[1], y[1], x[2], y[2]]);
    a.as_coeffs().iter().all(|v| v.is_finite()).then_some(a)
}

/// Whether `p` lies inside the polygon `poly` (even-odd).
fn inside(poly: &[Point], p: Point) -> bool {
    let mut is = false;
    let mut j = poly.len().wrapping_sub(1);
    for (i, a) in poly.iter().enumerate() {
        let Some(b) = poly.get(j) else {
            break;
        };
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            is = !is;
        }
        j = i;
    }
    is
}

/// `shape` (in a space `parent` maps into the contents' own) as face `k`
/// of a cloth split by creases shows it: printed on the box's net when it
/// is one of the backgrounds `bg`, a group holding one laid a part at a
/// time, anything else a sticker (see [`lay_sticker`]). False, and left as
/// it is, when none of it lands on that face.
fn lay_part(shape: &mut Shape, parent: Affine, lay: &Lay, k: usize) -> bool {
    if lay.bg.contains(&shape.id) {
        return lay_on_net(shape, parent, lay, k);
    }
    if !lay.bg.is_empty() && holds_any(shape, lay.bg) {
        let t = parent * shape.transform;
        if let ShapeKind::Group { children } = &mut shape.kind {
            children.retain_mut(|c| lay_part(c, t, lay, k));
            return !children.is_empty();
        }
    }
    lay_sticker(shape, parent, lay, k)
}

/// Whether a group `s` holds any of `ids`, at any depth.
fn holds_any(s: &Shape, ids: &[ShapeId]) -> bool {
    match &s.kind {
        ShapeKind::Group { children } => children
            .iter()
            .any(|c| ids.contains(&c.id) || holds_any(c, ids)),
        _ => false,
    }
}

/// The box round `pts`.
fn around(pts: &[Point]) -> Option<Rect> {
    let first = *pts.first()?;
    Some(
        pts.iter()
            .fold(Rect::from_points(first, first), |b, p| b.union_pt(*p)),
    )
}

/// `shape` (in a space `parent` maps into the contents' own) as face `k`
/// of a cloth split by creases shows it when it is printed on the box's
/// net: where the net puts it on that face. False, and left as it is,
/// when none of it lands on that face.
fn lay_on_net(shape: &mut Shape, parent: Affine, lay: &Lay, k: usize) -> bool {
    let cloth = lay.cloth;
    if !cloth.reaches_face(parent.transform_rect_bbox(shape.bounds()), k, None) {
        return false;
    }
    let map = |p: Point| cloth.point_on(k, p);
    let key = lay.key ^ (k as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let seen = around(cloth.face_outline(k));
    crate::live::warp_pictures(shape, Some(parent), &|pic, m| {
        crate::bitmap_warp::bend_seen(pic, m, key, seen, &map)
    });
    let face = cloth.face_outline(k);
    crate::live::reshape_painted(
        shape,
        parent,
        lay.b,
        &|p, b| bend_path(p, b, &map),
        &|s, t, before| carry_paint(s, t, before, &map, Some(face), lay.page),
    );
    !bent_away(shape)
}

/// `shape` (in a space `parent` maps into the contents' own) as face `k`
/// of a cloth split by creases shows it: laid as a sticker on the face its
/// middle is seen on, as it is drawn there (see [`Cloth::sticker_place`]),
/// folding over that face's edges onto the faces beyond (see
/// [`Faces::at_from`]), however big it is, a group as one sticker. `key` names
/// the cloth's shape, for the pictures bent on it. False, and left as it
/// is, when none of it lands on that face.
fn lay_sticker(shape: &mut Shape, parent: Affine, lay: &Lay, k: usize) -> bool {
    let cloth = lay.cloth;
    let placed = parent.transform_rect_bbox(shape.bounds());
    // Laid from the face it is seen on, however big it is: printing it on
    // the net is what making it a background is for.
    let (home, to) = cloth
        .sticker_place(placed.center())
        .unwrap_or((cloth.home_of(placed).0, Affine::IDENTITY));
    let on_net = to.transform_rect_bbox(placed);
    // Over a box's corner, where the net laid from `home` is open, what
    // the sticker has in the opening lies on no face: it goes on from its
    // own face straight over each edge, as its lines do in a box's
    // picture. With the faces named, over the edges it is seen across.
    let Some(net) = cloth.sticker_net(home, placed) else {
        return false;
    };
    if !cloth.reaches_face_on(on_net, k, &net) {
        return false;
    }
    let map = |p: Point| cloth.point_on_net(&net, k, to * p);
    let key = lay.key
        ^ (k as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (home as u64 + 1).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ net.key();
    let seen = around(cloth.face_outline(k));
    crate::live::warp_pictures(shape, Some(parent), &|pic, m| {
        crate::bitmap_warp::bend_seen(pic, m, key, seen, &map)
    });
    let face = cloth.face_outline(k);
    crate::live::reshape_painted(
        shape,
        parent,
        lay.b,
        &|p, b| bend_path(p, b, &map),
        &|s, t, before| carry_paint(s, t, before, &map, Some(face), lay.page),
    );
    !bent_away(shape)
}

/// The parts of `laid`, a clip frame on a cloth split by creases as the
/// Cloth effect leaves it, one a face: each part's outline and the
/// contents as that face shows them. None when it is not split.
pub fn face_parts(laid: &Shape) -> Option<Vec<(&Shape, &[Shape])>> {
    let ShapeKind::ClipFrame { contents, .. } = &laid.kind else {
        return None;
    };
    let parts: Vec<(&Shape, &[Shape])> = contents
        .iter()
        .filter(|c| c.id == laid.id)
        .filter_map(|c| match &c.kind {
            ShapeKind::ClipFrame { frame, contents } => Some((&**frame, contents.as_slice())),
            _ => None,
        })
        .collect();
    (!parts.is_empty() && parts.len() == contents.len()).then_some(parts)
}

/// How contents are fitted onto a cloth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClothFit {
    /// In the middle, the size they have on the cloth kept.
    Center,
    /// As large as the cloth holds them whole, their proportions kept.
    Fit,
    /// Covering the whole cloth, their proportions kept (some of them
    /// falls outside).
    Fill,
    /// Corner to corner: their corners on the cloth's.
    Stretch,
}

/// Where in the cloth's box the contents' box `contents` (in the same
/// space) goes for them to lie on the cloth as `fit` says. Proportions
/// are the cloth's own: measured along its sides, not across its box, so
/// a page kept in proportion on a turned or curved cloth looks so on it.
pub fn fit_target(cloth: &Cloth, contents: Rect, fit: ClothFit) -> Rect {
    let f = cloth.bounds;
    let (cw, ch) = (contents.width(), contents.height());
    if fit == ClothFit::Stretch || cw < 1e-9 || ch < 1e-9 {
        return f;
    }
    let (wc, hc) = cloth.size();
    if wc < 1e-9 || hc < 1e-9 {
        return f;
    }
    // Units of the box for one mm along the cloth, across and up.
    let (kx, ky) = (f.width() / wc, f.height() / hc);
    let s = match fit {
        ClothFit::Center => 1.0,
        ClothFit::Fit => (wc / cw).min(hc / ch),
        ClothFit::Fill | ClothFit::Stretch => (wc / cw).max(hc / ch),
    };
    let (tw, th) = (cw * s * kx, ch * s * ky);
    let c = f.center();
    Rect::new(
        c.x - tw / 2.0,
        c.y - th / 2.0,
        c.x + tw / 2.0,
        c.y + th / 2.0,
    )
}

/// The scale and move that take box `from` onto box `to`.
pub fn box_to_box(from: Rect, to: Rect) -> Affine {
    let sx = if from.width() > 1e-12 {
        to.width() / from.width()
    } else {
        1.0
    };
    let sy = if from.height() > 1e-12 {
        to.height() / from.height()
    } else {
        1.0
    };
    Affine::translate(Vec2::new(to.x0, to.y0))
        * Affine::scale_non_uniform(sx, sy)
        * Affine::translate(Vec2::new(-from.x0, -from.y0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::ShapeId;

    fn close(a: Point, b: Point, tol: f64) -> bool {
        (a - b).hypot() < tol
    }

    fn rect_path(x0: f64, y0: f64, x1: f64, y1: f64) -> BezPath {
        Rect::new(x0, y0, x1, y1).to_path(1e-6)
    }

    /// A clip frame of `frame_path` holding a horizontal line across the
    /// frame's box at height `y`.
    fn clip(frame_path: BezPath, y: f64) -> Shape {
        let b = frame_path.bounding_box();
        let frame = Shape::new(
            ShapeId(10),
            ShapeKind::Path {
                path: frame_path,
                closed: true,
            },
        );
        let mut line = BezPath::new();
        line.move_to(Point::new(b.x0, y));
        line.line_to(Point::new(b.x1, y));
        let content = Shape::new(
            ShapeId(11),
            ShapeKind::Path {
                path: line,
                closed: false,
            },
        );
        Shape::new(
            ShapeId(12),
            ShapeKind::ClipFrame {
                frame: Box::new(frame),
                contents: vec![content],
            },
        )
    }

    fn content_path(s: &Shape) -> BezPath {
        match &s.kind {
            ShapeKind::ClipFrame { contents, .. } => contents[0].page_path(),
            _ => panic!("not a clip frame"),
        }
    }

    /// A rectangle of the contents.
    fn rect_shape(id: u64, r: Rect) -> Shape {
        Shape::new(
            ShapeId(id),
            ShapeKind::Rect {
                rect: r,
                radius: 0.0,
                corners: None,
            },
        )
    }

    /// The contents keep the size they have in the frame's box: making one
    /// of them larger (a word on a label) leaves the others as they lie,
    /// where laying the box they fill together over the cloth shrank them.
    #[test]
    fn a_grown_content_leaves_the_others_as_they_lie() {
        let lay = |word: Rect| -> Rect {
            let frame = Shape::new(
                ShapeId(10),
                ShapeKind::Path {
                    path: rect_path(10.0, 10.0, 50.0, 70.0),
                    closed: true,
                },
            );
            let label = rect_shape(11, Rect::new(10.0, 10.0, 50.0, 70.0));
            let mut s = Shape::new(
                ShapeId(12),
                ShapeKind::ClipFrame {
                    frame: Box::new(frame),
                    contents: vec![label, rect_shape(13, word)],
                },
            );
            s.effects.push(crate::live::Effect::Cloth {
                cols: 6,
                rows: 6,
                moves: Vec::new(),
                corners: None,
                wrinkles: Vec::new(),
                creases: Vec::new(),
                faces: Vec::new(),
                face_corners: Vec::new(),
                backgrounds: Vec::new(),
            });
            content_path(&crate::live::evaluate(&s).main).bounding_box()
        };
        for word in [
            Rect::new(20.0, 30.0, 40.0, 40.0),
            Rect::new(-60.0, 0.0, 120.0, 80.0),
        ] {
            let laid = lay(word);
            for (a, b) in [
                (laid.x0, 10.0),
                (laid.y0, 10.0),
                (laid.x1, 50.0),
                (laid.y1, 70.0),
            ] {
                assert!((a - b).abs() < 1e-6, "{word:?} {laid:?}");
            }
        }
    }

    /// Fitting a page onto a cloth: corner to corner, whole in proportion,
    /// or covering it in proportion; on a turned page of the page's own
    /// proportions, all fill it (proportions measured along the cloth).
    #[test]
    fn contents_fit_the_cloth_in_its_own_proportions() {
        let cloth = Cloth::new(&rect_path(10.0, 10.0, 50.0, 70.0), 6, 6, &[], None).expect("cloth");
        let page = Rect::new(100.0, -40.0, 310.0, 257.0);
        let near = |a: Rect, b: Rect| {
            [(a.x0, b.x0), (a.y0, b.y0), (a.x1, b.x1), (a.y1, b.y1)]
                .iter()
                .all(|(p, q)| (p - q).abs() < 1e-3)
        };
        assert!(near(
            fit_target(&cloth, page, ClothFit::Stretch),
            cloth.bounds
        ));
        let fit = fit_target(&cloth, page, ClothFit::Fit);
        assert!(
            (fit.width() - 40.0).abs() < 1e-6 && fit.height() < 60.0,
            "{fit:?}"
        );
        assert!(
            (fit.width() / fit.height() - 210.0 / 297.0).abs() < 1e-6,
            "{fit:?}"
        );
        let fill = fit_target(&cloth, page, ClothFit::Fill);
        assert!(
            (fill.height() - 60.0).abs() < 1e-6 && fill.width() > 40.0,
            "{fill:?}"
        );
        let center = fit_target(&cloth, Rect::new(0.0, 0.0, 8.0, 6.0), ClothFit::Center);
        assert!((center.width() - 8.0).abs() < 1e-6 && (center.height() - 6.0).abs() < 1e-6);
        // A page 30 x 40 turned 35 degrees: its box is wider than it, but
        // a page of its proportions fits it whole.
        let (c, s) = (35f64.to_radians().cos(), 35f64.to_radians().sin());
        let turn = |x: f64, y: f64| Point::new(x * c - y * s, x * s + y * c);
        let mut p = BezPath::new();
        p.move_to(turn(0.0, 0.0));
        p.line_to(turn(30.0, 0.0));
        p.line_to(turn(30.0, 40.0));
        p.line_to(turn(0.0, 40.0));
        p.close_path();
        let turned = Cloth::new(&p, 6, 6, &[], None).expect("turned");
        let fit = fit_target(&turned, Rect::new(0.0, 0.0, 300.0, 400.0), ClothFit::Fit);
        assert!(near(fit, turned.bounds), "{fit:?} {:?}", turned.bounds);
    }

    /// Over a rectangle with no pulls the cloth leaves every point where
    /// it was: laying a design on a flat cloth changes nothing.
    #[test]
    fn a_flat_cloth_leaves_the_contents_as_they_are() {
        let cloth = Cloth::new(&rect_path(0.0, 0.0, 40.0, 20.0), 8, 4, &[], None).expect("cloth");
        for p in [
            Point::new(0.0, 0.0),
            Point::new(13.0, 7.0),
            Point::new(40.0, 20.0),
            Point::new(25.5, 19.0),
        ] {
            assert!(
                close(cloth.point(p), p, 1e-6),
                "{p:?} -> {:?}",
                cloth.point(p)
            );
        }
    }

    /// A group on a cloth bends as its objects do, one in a group inside
    /// it too: every point of theirs lands where the cloth takes it, and
    /// the same objects with no group round them land on the same places.
    #[test]
    fn a_group_on_the_cloth_bends_point_by_point() {
        // A box whose top side dips in the middle.
        let mut outline = BezPath::new();
        outline.move_to(Point::new(0.0, 0.0));
        outline.line_to(Point::new(40.0, 0.0));
        outline.line_to(Point::new(40.0, 20.0));
        outline.curve_to(
            Point::new(28.0, 12.0),
            Point::new(12.0, 12.0),
            Point::new(0.0, 20.0),
        );
        outline.close_path();
        let cloth = Cloth::new(&outline, 8, 8, &[], None).expect("cloth");
        let parts = || {
            [
                rect_shape(21, Rect::new(4.0, 8.0, 12.0, 16.0)),
                rect_shape(22, Rect::new(15.0, 6.0, 25.0, 18.0)),
                rect_shape(23, Rect::new(28.0, 2.0, 36.0, 14.0)),
            ]
        };
        let group =
            |id: u64, children: Vec<Shape>| Shape::new(ShapeId(id), ShapeKind::Group { children });
        let [a, b, c] = parts();
        let nested = group(30, vec![a, group(31, vec![b, c])]);
        let laid = |contents: Vec<Shape>| {
            let frame = Shape::new(
                ShapeId(10),
                ShapeKind::Path {
                    path: outline.clone(),
                    closed: true,
                },
            );
            let mut s = Shape::new(
                ShapeId(12),
                ShapeKind::ClipFrame {
                    frame: Box::new(frame),
                    contents,
                },
            );
            s.effects.push(crate::live::Effect::Cloth {
                cols: 8,
                rows: 8,
                moves: Vec::new(),
                corners: None,
                wrinkles: Vec::new(),
                creases: Vec::new(),
                faces: Vec::new(),
                face_corners: Vec::new(),
                backgrounds: Vec::new(),
            });
            let main = crate::live::evaluate(&s).main;
            let mut out = Vec::new();
            let mut stack = match &main.kind {
                ShapeKind::ClipFrame { contents, .. } => contents.clone(),
                _ => panic!("not a clip frame"),
            };
            while let Some(s) = stack.pop() {
                match &s.kind {
                    ShapeKind::Group { children } => {
                        stack.extend(children.iter().cloned().map(|mut c| {
                            c.transform_by(s.transform);
                            c
                        }))
                    }
                    _ => out.push((s.id, s.page_path())),
                }
            }
            out.sort_by_key(|(id, _)| id.0);
            out
        };
        let grouped = laid(vec![nested]);
        let alone = laid(parts().to_vec());
        assert_eq!(grouped.len(), 3);
        let mut moved = 0.0f64;
        for (((id, path), (_, single)), flat) in grouped.iter().zip(&alone).zip(parts()) {
            let r = flat.page_path().bounding_box();
            // Points all round the object, corners and sides.
            for k in 0..=8 {
                let t = f64::from(k) / 8.0;
                for p in [
                    Point::new(r.x0 + r.width() * t, r.y0),
                    Point::new(r.x0 + r.width() * t, r.y1),
                    Point::new(r.x0, r.y0 + r.height() * t),
                    Point::new(r.x1, r.y0 + r.height() * t),
                ] {
                    let q = cloth.point(p);
                    moved = moved.max((q - p).hypot());
                    for (what, path) in [("grouped", path), ("alone", single)] {
                        let d = path
                            .segments()
                            .map(|s| {
                                kurbo::ParamCurveNearest::nearest(&s, q, 1e-6)
                                    .distance_sq
                                    .sqrt()
                            })
                            .fold(f64::INFINITY, f64::min);
                        assert!(d < 0.05, "{what} {id:?}: {p:?} -> {q:?}, off by {d}");
                    }
                }
            }
        }
        assert!(moved > 1.0, "the cloth bends them: {moved}");
    }

    /// The cloth's edge is the outline: a point on the edge of the box
    /// goes onto the frame's curve, also where a side bows in.
    #[test]
    fn the_cloth_edge_follows_the_outline() {
        // A box whose top side dips by 6 mm in the middle.
        let mut p = BezPath::new();
        p.move_to(Point::new(0.0, 0.0));
        p.line_to(Point::new(40.0, 0.0));
        p.line_to(Point::new(40.0, 20.0));
        p.curve_to(
            Point::new(28.0, 12.0),
            Point::new(12.0, 12.0),
            Point::new(0.0, 20.0),
        );
        p.close_path();
        let cloth = Cloth::new(&p, 8, 8, &[], None).expect("cloth");
        let top_mid = cloth.point(Point::new(20.0, cloth.bounds.y1));
        // The curve's middle: 20 + 0.75 * (12 - 20) = 14.
        assert!(close(top_mid, Point::new(20.0, 14.0), 0.05), "{top_mid:?}");
        // The middle of the cloth comes down too: it bends inside.
        let mid = cloth.point(Point::new(20.0, cloth.bounds.center().y));
        assert!(mid.y < cloth.bounds.center().y - 0.5, "{mid:?}");
    }

    /// A pull on an inner grid point moves that point by the pull and
    /// fades out towards its neighbours; the edge stays on the outline.
    #[test]
    fn a_pulled_point_moves_by_its_pull_and_the_edge_stays() {
        let outline = rect_path(0.0, 0.0, 40.0, 40.0);
        let (cols, rows) = (4u8, 4u8);
        let mut moves = vec![Vec2::ZERO; grid_len(cols, rows)];
        // The middle point, (2, 2).
        moves[2 * 5 + 2] = Vec2::new(3.0, -2.0);
        // A pull on an edge point is not read.
        moves[2] = Vec2::new(0.0, 9.0);
        let cloth = Cloth::new(&outline, cols, rows, &moves, None).expect("cloth");
        let grid = cloth.grid();
        assert!(
            close(grid[12], Point::new(23.0, 18.0), 1e-9),
            "{:?}",
            grid[12]
        );
        assert!(close(grid[2], Point::new(20.0, 0.0), 1e-9), "{:?}", grid[2]);
        // Halfway to a neighbour the pull is weaker but there.
        let half = cloth.point(Point::new(25.0, 20.0));
        assert!(half.x > 25.0 && half.x < 28.0, "{half:?}");
    }

    /// The Cloth effect bends a clip frame's contents along the frame's
    /// outline and leaves the frame itself alone; with the effect taken
    /// off, the contents are as they were (it is live).
    #[test]
    fn the_cloth_effect_bends_the_contents_and_not_the_frame() {
        let mut p = BezPath::new();
        p.move_to(Point::new(0.0, 0.0));
        p.line_to(Point::new(40.0, 0.0));
        p.line_to(Point::new(40.0, 20.0));
        p.curve_to(
            Point::new(28.0, 12.0),
            Point::new(12.0, 12.0),
            Point::new(0.0, 20.0),
        );
        p.close_path();
        let mut s = clip(p.clone(), 19.0);
        let flat = content_path(&s);
        s.effects.push(crate::live::Effect::Cloth {
            cols: 8,
            rows: 8,
            moves: Vec::new(),
            corners: None,
            wrinkles: Vec::new(),
            creases: Vec::new(),
            faces: Vec::new(),
            face_corners: Vec::new(),
            backgrounds: Vec::new(),
        });
        let ev = crate::live::evaluate(&s);
        let bent = content_path(&ev.main);
        // The line near the top dips with the top side.
        let lowest = bent
            .elements()
            .iter()
            .filter_map(|el| match el {
                crate::geometry::PathEl::LineTo(q) | crate::geometry::PathEl::MoveTo(q) => {
                    Some(q.y)
                }
                _ => None,
            })
            .fold(f64::INFINITY, f64::min);
        assert!(lowest < 16.0, "lowest {lowest}");
        // The frame is untouched.
        let ShapeKind::ClipFrame { frame, .. } = &ev.main.kind else {
            panic!("not a clip frame");
        };
        assert_eq!(frame.page_path(), p);
        // Off again: the line is straight as before.
        s.effects.clear();
        assert_eq!(content_path(&crate::live::evaluate(&s).main), flat);
    }

    /// The cloth follows a change of the frame: the same effect over a
    /// frame whose side was moved lays the contents along the new side.
    #[test]
    fn the_cloth_follows_the_frame_when_it_changes() {
        let effect = crate::live::Effect::Cloth {
            cols: 6,
            rows: 6,
            moves: Vec::new(),
            corners: None,
            wrinkles: Vec::new(),
            creases: Vec::new(),
            faces: Vec::new(),
            face_corners: Vec::new(),
            backgrounds: Vec::new(),
        };
        let mut a = clip(rect_path(0.0, 0.0, 40.0, 20.0), 10.0);
        a.effects.push(effect.clone());
        // The right side leant out: a trapezoid.
        let mut t = BezPath::new();
        t.move_to(Point::new(0.0, 0.0));
        t.line_to(Point::new(50.0, 0.0));
        t.line_to(Point::new(40.0, 20.0));
        t.line_to(Point::new(0.0, 20.0));
        t.close_path();
        let mut b = clip(t, 10.0);
        b.effects.push(effect);
        let ea = content_path(&crate::live::evaluate(&a).main).bounding_box();
        let eb = content_path(&crate::live::evaluate(&b).main).bounding_box();
        assert!((ea.x1 - 40.0).abs() < 1e-6, "{ea:?}");
        // Halfway up the leaning side is at 45.
        assert!((eb.x1 - 45.0).abs() < 0.05, "{eb:?}");
    }

    /// Making the grid finer keeps the shape the pulls gave the cloth;
    /// no pulls stay none.
    #[test]
    fn a_finer_grid_keeps_the_pulls() {
        let (cols, rows) = (4u8, 4u8);
        let mut moves = vec![Vec2::ZERO; grid_len(cols, rows)];
        moves[2 * 5 + 2] = Vec2::new(3.0, -2.0);
        let finer = resample_moves(&moves, cols, rows, 8, 8);
        assert_eq!(finer.len(), grid_len(8, 8));
        // The old middle point is the new (4, 4).
        assert!((finer[4 * 9 + 4] - Vec2::new(3.0, -2.0)).hypot() < 1e-9);
        assert!(resample_moves(&[], cols, rows, 8, 8).is_empty());
        let outline = rect_path(0.0, 0.0, 40.0, 40.0);
        let a = Cloth::new(&outline, cols, rows, &moves, None).expect("a");
        let b = Cloth::new(&outline, 8, 8, &finer, None).expect("b");
        let p = Point::new(20.0, 20.0);
        assert!(close(a.point(p), b.point(p), 1e-6));
    }

    /// Effects with a Cloth read back from a file as they were.
    #[test]
    fn the_cloth_effect_round_trips_through_json() {
        let e = crate::live::Effect::Cloth {
            cols: 10,
            rows: 6,
            moves: vec![Vec2::new(1.0, 2.0); grid_len(10, 6)],
            corners: Some([
                Point::new(0.1, 0.0),
                Point::new(1.0, 0.0),
                Point::new(1.0, 1.0),
                Point::new(0.0, 0.9),
            ]),
            wrinkles: vec![ClothWrinkle {
                points: vec![
                    Point::new(0.2, 0.2),
                    Point::new(0.5, 0.6),
                    Point::new(0.8, 0.7),
                ],
                width: 0.05,
                strength: 0.6,
            }],
            creases: vec![ClothCrease {
                points: vec![
                    Point::new(0.0, 0.6),
                    Point::new(0.5, 0.5),
                    Point::new(1.0, 0.6),
                ],
                bends: vec![None, Some(Point::new(0.8, 0.4))],
            }],
            faces: vec![ClothFaceName {
                at: Point::new(0.3, 0.8),
                name: FaceName::Top,
            }],
            face_corners: Vec::new(),
            backgrounds: vec![ClothBackground {
                id: ShapeId(5),
                stretch: [2.0, 0.0, 0.0, 1.5, -3.0, 4.0],
            }],
        };
        let json = serde_json::to_string(&e).expect("json");
        assert!(json.contains("\"cloth\""), "{json}");
        let back: crate::live::Effect = serde_json::from_str(&json).expect("back");
        assert_eq!(back, e);
    }

    /// On a cloth split in two by a crease, what fits on one half is a
    /// sticker; what is wider or taller than it is printed on the net.
    #[test]
    fn what_fits_a_face_is_a_sticker_and_the_rest_is_printed() {
        let page = rect_path(0.0, 0.0, 40.0, 20.0);
        let crease = ClothCrease::straight(vec![Point::new(0.5, -0.05), Point::new(0.5, 1.05)]);
        let cloth = Cloth::new(&page, 8, 4, &[], None)
            .expect("cloth")
            .with_creases(&[crease]);
        assert_eq!(cloth.faces(), 2);
        let small = Rect::new(15.0, 5.0, 25.0, 15.0);
        let (home, _) = cloth.home_of(small);
        assert!(cloth.fits_face(small, home));
        let band = Rect::new(2.0, 2.0, 38.0, 6.0);
        let (home, many) = cloth.home_of(band);
        assert_eq!(many, 2);
        assert!(!cloth.fits_face(band, home));
        let tall = Rect::new(2.0, -10.0, 8.0, 30.0);
        let (home, _) = cloth.home_of(tall);
        assert!(
            !cloth.fits_face(tall, home),
            "taller than its face, though on one face only"
        );
    }

    /// Split by a crease, each face keeps only what lands on it: a line
    /// across the whole cloth shows on both halves, a small square on the
    /// left half only on that one.
    #[test]
    fn each_face_keeps_only_what_lands_on_it() {
        let mut s = clip(rect_path(0.0, 0.0, 40.0, 20.0), 10.0);
        let square = Shape::new(
            ShapeId(13),
            ShapeKind::Path {
                path: rect_path(3.0, 3.0, 8.0, 8.0),
                closed: true,
            },
        );
        if let ShapeKind::ClipFrame { contents, .. } = &mut s.kind {
            contents.push(square);
        }
        for bg in [
            Vec::new(),
            vec![ClothBackground {
                id: ShapeId(11),
                stretch: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            }],
        ] {
            let mut laid = s.clone();
            laid.effects.push(crate::live::Effect::Cloth {
                cols: 8,
                rows: 4,
                moves: Vec::new(),
                corners: None,
                wrinkles: Vec::new(),
                creases: vec![ClothCrease::straight(vec![
                    Point::new(0.5, -0.05),
                    Point::new(0.5, 1.05),
                ])],
                faces: Vec::new(),
                face_corners: Vec::new(),
                backgrounds: bg.clone(),
            });
            let ev = crate::live::evaluate(&laid).main;
            let parts = face_parts(&ev).expect("split");
            assert_eq!(parts.len(), 2);
            for (frame, contents) in parts {
                let left = frame.bounds().center().x < 20.0;
                let ids: Vec<u64> = contents.iter().map(|c| c.id.0).collect();
                let want: Vec<u64> = if left { vec![11, 13] } else { vec![11] };
                assert_eq!(ids, want, "backgrounds {}, left {left}", bg.len());
            }
        }
    }

    /// Two letters either side of a crease, in one outline: each face keeps
    /// its own letter alone, the other not left as a flat line on the
    /// crease. So it is off the side of a cloth with no crease; an open
    /// line, which has no area to lose, stays.
    #[test]
    fn letters_past_an_edge_are_not_left_flat_on_it() {
        let mut two = rect_path(4.0, 4.0, 10.0, 12.0);
        two.extend(rect_path(28.0, 4.0, 34.0, 12.0));
        let lay = |two: BezPath, creases: Vec<ClothCrease>| {
            let mut s = clip(rect_path(0.0, 0.0, 40.0, 20.0), 10.0);
            if let ShapeKind::ClipFrame { contents, .. } = &mut s.kind {
                contents.push(Shape::new(
                    ShapeId(13),
                    ShapeKind::Path {
                        path: two,
                        closed: true,
                    },
                ));
            }
            s.effects.push(crate::live::Effect::Cloth {
                cols: 8,
                rows: 4,
                moves: Vec::new(),
                corners: None,
                wrinkles: Vec::new(),
                creases,
                faces: Vec::new(),
                face_corners: Vec::new(),
                backgrounds: Vec::new(),
            });
            crate::live::evaluate(&s).main
        };
        let starts = |s: &Shape| {
            let moves =
                |e: &&crate::geometry::PathEl| matches!(e, crate::geometry::PathEl::MoveTo(_));
            s.page_path().elements().iter().filter(moves).count()
        };
        let middle = ClothCrease::straight(vec![Point::new(0.5, 0.0), Point::new(0.5, 1.0)]);
        let split = lay(two.clone(), vec![middle]);
        let parts = face_parts(&split).expect("split");
        assert_eq!(parts.len(), 2);
        for (_, contents) in parts {
            let letters = contents
                .iter()
                .find(|c| c.id == ShapeId(13))
                .expect("a letter on each face");
            assert_eq!(starts(letters), 1);
            assert!(letters.page_path().area().abs() > 40.0);
            assert!(
                contents.iter().any(|c| c.id == ShapeId(11)),
                "the open line is on each face"
            );
        }
        // Off the right side of a cloth with no crease.
        let whole = lay(Affine::translate((14.0, 0.0)) * two, Vec::new());
        let ShapeKind::ClipFrame { contents, .. } = &whole.kind else {
            panic!("not a clip frame");
        };
        let letters = contents
            .iter()
            .find(|c| c.id == ShapeId(13))
            .expect("the first letter");
        assert_eq!(starts(letters), 1);
    }

    /// A fountain fill across a crease runs on over it, its ends where
    /// they lie on the page on each face, as a sticker and printed on the
    /// net: placed on each face's piece box it started again on each face.
    #[test]
    fn a_fountain_runs_on_over_a_crease() {
        use crate::style::{Fill, Fountain, FountainKind};
        use crate::Color;
        let mut s = clip(rect_path(0.0, 0.0, 40.0, 20.0), 10.0);
        let mut band = rect_shape(13, Rect::new(0.0, 8.0, 40.0, 12.0));
        band.fill = Fill::Fountain(Fountain::two(
            FountainKind::Linear,
            Color::rgb8(255, 0, 0),
            Color::rgb8(0, 0, 255),
            0.0,
        ));
        if let ShapeKind::ClipFrame { contents, .. } = &mut s.kind {
            contents.push(band);
        }
        for bg in [
            Vec::new(),
            vec![ClothBackground {
                id: ShapeId(13),
                stretch: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            }],
        ] {
            let mut laid = s.clone();
            laid.effects.push(crate::live::Effect::Cloth {
                cols: 8,
                rows: 4,
                moves: Vec::new(),
                corners: None,
                wrinkles: Vec::new(),
                creases: vec![ClothCrease::straight(vec![
                    Point::new(0.5, -0.05),
                    Point::new(0.5, 1.05),
                ])],
                faces: Vec::new(),
                face_corners: Vec::new(),
                backgrounds: bg.clone(),
            });
            let ev = crate::live::evaluate(&laid).main;
            let parts = face_parts(&ev).expect("split");
            let mut seen = 0;
            for (_, contents) in parts {
                for c in contents.iter().filter(|c| c.id == ShapeId(13)) {
                    let Fill::Fountain(f) = &c.fill else {
                        panic!("not a fountain");
                    };
                    let b = c.page_path().bounding_box();
                    let h = f.handles.unwrap_or_else(|| f.default_handles(b));
                    let (from, to) = (
                        Fountain::rel_to_page(b, h.start),
                        Fountain::rel_to_page(b, h.end),
                    );
                    assert!(
                        (from.x - 0.0).abs() < 1.0 && (to.x - 40.0).abs() < 1.0,
                        "backgrounds {}: {from:?} {to:?} on {b:?}",
                        bg.len()
                    );
                    seen += 1;
                }
            }
            assert_eq!(seen, 2, "the band on both faces");
        }
    }

    /// A symbol placed on a cloth is drawn bent on it: the cloth is given
    /// what it draws, not its placeholder box.
    #[test]
    fn a_symbol_on_a_cloth_is_drawn_bent() {
        use crate::document::Symbol;
        let mut s = clip(rect_path(0.0, 0.0, 40.0, 20.0), 10.0);
        let mut inst = Shape::new(ShapeId(13), ShapeKind::SymbolInstance { index: 0 });
        inst.transform = Affine::translate((5.0, 4.0));
        if let ShapeKind::ClipFrame { contents, .. } = &mut s.kind {
            contents.push(inst);
        }
        s.effects.push(crate::live::Effect::Cloth {
            cols: 8,
            rows: 4,
            moves: Vec::new(),
            corners: None,
            wrinkles: Vec::new(),
            creases: Vec::new(),
            faces: Vec::new(),
            face_corners: Vec::new(),
            backgrounds: Vec::new(),
        });
        let symbols = vec![Symbol {
            name: "Box".into(),
            shape: rect_shape(0, Rect::new(0.0, 0.0, 30.0, 12.0)),
        }];
        let ev = crate::live::evaluate_with(&s, &symbols).main;
        let ShapeKind::ClipFrame { contents, .. } = &ev.kind else {
            panic!("not a clip frame");
        };
        let drawn = contents
            .iter()
            .find(|c| c.id == ShapeId(13))
            .expect("the symbol");
        assert!(!matches!(drawn.kind, ShapeKind::SymbolInstance { .. }));
        let b = drawn.page_path().bounding_box();
        assert!(
            b.width() > 20.0,
            "drawn as the symbol, not its placeholder: {b:?}"
        );
    }

    /// The affine map nearest to an affine map is that map; one to a fold
    /// (each side its own) over a face is that face's side.
    #[test]
    fn the_nearest_affine_map_of_an_affine_map_is_itself() {
        let t = Affine::new([1.5, 0.2, -0.3, 0.8, 4.0, -2.0]);
        let r = Rect::new(0.0, 0.0, 10.0, 6.0);
        let a = nearest_affine(r, &|p| t * p, None).expect("affine");
        for (x, y) in a.as_coeffs().iter().zip(t.as_coeffs()) {
            assert!((x - y).abs() < 1e-9, "{a:?}");
        }
        let fold = |p: Point| {
            if p.x < 5.0 {
                p
            } else {
                Point::new(40.0 - 2.0 * p.x, p.y + 30.0)
            }
        };
        let left = [
            Point::new(-1.0, -1.0),
            Point::new(5.0, -1.0),
            Point::new(5.0, 7.0),
            Point::new(-1.0, 7.0),
        ];
        let a = nearest_affine(r, &fold, Some(&left)).expect("affine");
        assert!(
            close(a * Point::new(1.0, 2.0), Point::new(1.0, 2.0), 1e-6),
            "{a:?}"
        );
    }

    /// A crease drawn with the pen runs straight between its points and
    /// bends through its control points; one saved before creases could
    /// bend reads as straight.
    #[test]
    fn a_pen_crease_bends_only_where_it_is_bent() {
        let c = ClothCrease {
            points: vec![
                Point::new(0.0, 0.0),
                Point::new(1.0, 0.0),
                Point::new(1.0, 1.0),
            ],
            bends: vec![None, Some(Point::new(2.0, 0.5))],
        };
        let line = c.line();
        assert_eq!(line.len(), 3 + CREASE_CURVE_STEPS - 1);
        assert_eq!(line[1], Point::new(1.0, 0.0));
        assert_eq!(line.last(), Some(&Point::new(1.0, 1.0)));
        let mid = c.at(1, 0.5).expect("mid");
        assert!(
            (mid.x - 1.5).abs() < 1e-9 && (mid.y - 0.5).abs() < 1e-9,
            "{mid:?}"
        );
        let through = c.bend_through(1, mid).expect("bend");
        assert!((through - Point::new(2.0, 0.5)).hypot() < 1e-9);
        let old: ClothCrease =
            serde_json::from_str(r#"{"points":[{"x":0.0,"y":0.0},{"x":1.0,"y":1.0}]}"#)
                .expect("old");
        assert!(old.bends.is_empty() && old.bend(0).is_none());
        assert_eq!(old.line().len(), 2);
        let json = serde_json::to_string(&ClothCrease::straight(old.points.clone())).expect("json");
        assert!(!json.contains("bends"), "{json}");
        // A control point that is not a number bends nothing.
        let bad = ClothCrease {
            points: old.points.clone(),
            bends: vec![Some(Point::new(f64::NAN, 0.0))],
        };
        assert_eq!(bad.line().len(), 2);
    }

    /// A wrinkle draws the contents near its line in toward it, fading
    /// further off and toward its ends, and never folds them over.
    #[test]
    fn a_wrinkle_draws_the_contents_in_toward_its_line() {
        let page = rect_path(0.0, 0.0, 100.0, 50.0);
        let wrinkle = ClothWrinkle {
            points: vec![Point::new(0.1, 0.5), Point::new(0.9, 0.5)],
            width: 0.1,
            strength: 0.6,
        };
        let cloth = Cloth::new(&page, 6, 6, &[], None)
            .expect("cloth")
            .with_wrinkles(&[wrinkle]);
        assert_eq!(cloth.wrinkle_lines().len(), 1);
        let near = cloth.point(Point::new(50.0, 27.0));
        assert!(near.y > 25.0 && near.y < 26.2, "{near:?}");
        let far = cloth.point(Point::new(50.0, 45.0));
        assert!((far - Point::new(50.0, 45.0)).hypot() < 1e-3, "{far:?}");
        // Past its end it fades to next to nothing: under a hundredth of
        // what it moves the same point by in its middle.
        let middle = (near - Point::new(50.0, 27.0)).hypot();
        let past_end = cloth.point(Point::new(5.0, 27.0));
        assert!(
            (past_end - Point::new(5.0, 27.0)).hypot() < middle / 100.0,
            "{past_end:?} {middle}"
        );
        // A line across the whole cloth through the middle: the middle's
        // pull is about the strength's share of the distance.
        assert!(
            (middle - 2.0 * 0.6 * (-(2.0f64 / 5.0).powi(2)).exp()).abs() < 0.05,
            "{middle}"
        );
        let mut last = f64::NEG_INFINITY;
        for k in 0..=200 {
            let y = 15.0 + k as f64 * 0.1;
            let q = cloth.point(Point::new(50.0, y));
            assert!(q.y > last, "{y}");
            last = q.y;
        }
        // Too strong a wrinkle is held below folding over.
        let strong = ClothWrinkle {
            points: vec![Point::new(0.1, 0.5), Point::new(0.9, 0.5)],
            width: 0.1,
            strength: 5.0,
        };
        let c = Cloth::new(&page, 6, 6, &[], None)
            .expect("cloth")
            .with_wrinkles(&[strong]);
        let (a, b) = (
            c.point(Point::new(50.0, 24.9)),
            c.point(Point::new(50.0, 25.1)),
        );
        assert!(b.y > a.y);
    }

    /// Wrinkles drawn right across the cloth, past its edge, and on top of
    /// one another leave its edge exactly on the outline: the contents'
    /// edge never parts from the frame.
    #[test]
    fn wrinkles_leave_the_cloth_edge_on_the_outline() {
        let page = rect_path(0.0, 0.0, 100.0, 50.0);
        let across = |y: f64| ClothWrinkle {
            points: vec![
                Point::new(-0.2, y),
                Point::new(0.5, y + 0.1),
                Point::new(1.2, y),
            ],
            width: 0.15,
            strength: WRINKLE_MAX_STRENGTH,
        };
        let up = ClothWrinkle {
            points: vec![
                Point::new(0.97, -0.1),
                Point::new(0.98, 0.5),
                Point::new(0.97, 1.1),
            ],
            width: 0.15,
            strength: WRINKLE_MAX_STRENGTH,
        };
        let cloth = Cloth::new(&page, 6, 6, &[], None)
            .expect("cloth")
            .with_wrinkles(&[across(0.5), across(0.55), up]);
        for k in 0..=100 {
            let f = k as f64 / 100.0;
            for p in [
                Point::new(100.0 * f, 0.0),
                Point::new(100.0 * f, 50.0),
                Point::new(0.0, 50.0 * f),
                Point::new(100.0, 50.0 * f),
            ] {
                let q = cloth.point(p);
                assert!((q - p).hypot() < 1e-9, "{p:?} -> {q:?}");
            }
        }
        // Inside, they still draw in.
        let q = cloth.point(Point::new(50.0, 33.0));
        assert!(q.y < 32.0, "{q:?}");
    }
}
