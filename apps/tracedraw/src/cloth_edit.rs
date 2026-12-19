//! The Cloth of a clip frame (see `tracedraw_core::cloth` and
//! docs/behavior/clip-frame.md): turned on and off, its grid made finer or
//! coarser and its pulled points smoothed out from the clip frame bar;
//! its inner grid points dragged with the Shape tool as effect nodes
//! ([`CLOTH_NODE_BASE`]). Each change is one undo step.

use crate::app::App;
use tracedraw_core::{
    cloth,
    document::{Shape, ShapeKind},
    geometry::{Affine, Point, Vec2},
    live::Effect,
    Command, ShapeId,
};

/// The menu naming a face of a cloth (see [`App::cloth_face_menu_ui`]):
/// the clip frame, the face, where on screen, and whether it was opened
/// this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceMenu {
    pub clip: ShapeId,
    pub face: usize,
    pub at: egui::Pos2,
    pub fresh: bool,
}

/// The effect node number of a cloth's first grid point; its points
/// count on from it, row by row (past the mesh fill's nodes, below the
/// blur pins').
pub const CLOTH_NODE_BASE: usize = 800_000;

/// The colour a cloth's grid is drawn in at first: a green apart from the
/// blue of the selection and of the contents' outlines.
pub fn default_grid_color() -> tracedraw_core::Color {
    tracedraw_core::Color::rgb8(24, 170, 90)
}

/// How strong an empty cloth's checkerboard is at first, percent.
pub fn default_checker_opacity() -> f32 {
    100.0
}

/// The effect node number of a cloth's first corner (bottom-left of the
/// contents); the other three follow round it (below the blur pins').
pub const CLOTH_CORNER_BASE: usize = CLOTH_NODE_BASE + 50_000;

/// The grid point of a cloth an effect node number stands for.
pub fn cloth_node_of(index: usize) -> Option<usize> {
    index
        .checked_sub(CLOTH_NODE_BASE)
        .filter(|k| *k < cloth::grid_len(cloth::MAX_CELLS, cloth::MAX_CELLS))
}

/// The corner of a cloth an effect node number stands for (0 to 3).
pub fn cloth_corner_of(index: usize) -> Option<usize> {
    index.checked_sub(CLOTH_CORNER_BASE).filter(|k| *k < 4)
}

/// The Cloth effect of `s`: its place in the list, columns, rows, pulls
/// and the corners put by hand.
pub fn cloth_of(s: &Shape) -> Option<(usize, u8, u8, &Vec<Vec2>, Option<[Point; 4]>)> {
    s.effects.iter().enumerate().find_map(|(at, e)| match e {
        Effect::Cloth {
            cols,
            rows,
            moves,
            corners,
            ..
        } => Some((at, *cols, *rows, moves, *corners)),
        _ => None,
    })
}

/// The cloth laid over clip frame `s` with its effect's settings, in the
/// clip frame's own space (worked out once and kept while it stays the
/// same).
pub fn cloth_shape(s: &Shape) -> Option<std::sync::Arc<cloth::Cloth>> {
    let (_, cols, rows, moves, corners) = cloth_of(s)?;
    cloth::of_clip_frame(
        s,
        cols,
        rows,
        moves,
        corners.as_ref(),
        &cloth_wrinkles(s),
        &cloth_creases(s),
        &cloth_face_names(s),
        &cloth_face_corners(s),
    )
}

/// The faces' corners of the Cloth effect of `s` put by hand (none
/// without one).
pub fn cloth_face_corners(s: &Shape) -> Vec<cloth::ClothFaceCorners> {
    s.effects
        .iter()
        .find_map(|e| match e {
            Effect::Cloth { face_corners, .. } => Some(face_corners.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The faces of the Cloth effect of `s` named by hand (none without one).
pub fn cloth_face_names(s: &Shape) -> Vec<cloth::ClothFaceName> {
    s.effects
        .iter()
        .find_map(|e| match e {
            Effect::Cloth { faces, .. } => Some(faces.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The words a face's name is shown in (a key of the language files).
pub fn face_name_key(n: cloth::FaceName) -> &'static str {
    match n {
        cloth::FaceName::Front => "clip.cloth_face_front",
        cloth::FaceName::Back => "clip.cloth_face_back",
        cloth::FaceName::Top => "clip.cloth_face_top",
        cloth::FaceName::Bottom => "clip.cloth_face_bottom",
        cloth::FaceName::Left => "clip.cloth_face_left",
        cloth::FaceName::Right => "clip.cloth_face_right",
    }
}

/// A face of a cloth's label, shown while Draw Crease is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceLabel {
    /// The face, as the cloth counts them.
    pub face: usize,
    /// Where the label is drawn, on the page: well inside the face.
    pub at: Point,
    /// The name given by hand.
    pub name: Option<cloth::FaceName>,
    /// The name the cloth suggests, for a face with none given (none when
    /// another face was given it).
    pub guess: Option<cloth::FaceName>,
}

/// The labels of the faces of clip frame `s`'s cloth (none without
/// creases splitting it).
pub fn face_labels(s: &Shape) -> Vec<FaceLabel> {
    let Some(c) = cloth_shape(s) else {
        return Vec::new();
    };
    let names: Vec<Option<cloth::FaceName>> = (0..c.faces()).map(|k| c.face_name(k)).collect();
    let guesses = c.face_guesses();
    (0..c.faces())
        .filter_map(|k| {
            let at = s.transform * c.face_middle(k)?;
            let name = names[k];
            let guess = guesses
                .get(k)
                .copied()
                .flatten()
                .filter(|g| name.is_none() && !names.contains(&Some(*g)));
            Some(FaceLabel {
                face: k,
                at,
                name,
                guess,
            })
        })
        .collect()
}

/// The label of clip frame `s`'s cloth under page point `p`, at `zoom`
/// (labels keep their size on screen: about 80 by 22 pixels).
pub fn face_label_at(s: &Shape, p: Point, zoom: f64) -> Option<FaceLabel> {
    let zoom = zoom.max(1e-6);
    face_labels(s)
        .into_iter()
        .filter(|l| ((l.at.x - p.x) * zoom).abs() <= 40.0 && ((l.at.y - p.y) * zoom).abs() <= 11.0)
        .min_by(|a, b| (a.at - p).hypot().total_cmp(&(b.at - p).hypot()))
}

/// The objects laid as the background of the Cloth effect of `s` (none
/// without one).
pub fn cloth_backgrounds(s: &Shape) -> Vec<cloth::ClothBackground> {
    s.effects
        .iter()
        .find_map(|e| match e {
            Effect::Cloth { backgrounds, .. } => Some(backgrounds.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The contents of clip frame `s` spread corner to corner over its cloth
/// `cloth` as its background: the command that spreads them (None when
/// they lie so already) and each of them as a background. `page` takes
/// the clip frame's space to the page (its own transform and those of the
/// groups holding it).
fn spread_as_background(
    s: &Shape,
    page: Affine,
    cloth: &cloth::Cloth,
) -> (Option<Command>, Vec<cloth::ClothBackground>) {
    let ShapeKind::ClipFrame { contents, .. } = &s.kind else {
        return (None, Vec::new());
    };
    let Some(placed) = contents
        .iter()
        .map(|c| c.bounds())
        .reduce(|a, b| a.union(b))
    else {
        return (None, Vec::new());
    };
    let local = cloth::box_to_box(
        placed,
        cloth::fit_target(cloth, placed, cloth::ClothFit::Stretch),
    );
    let backgrounds = contents
        .iter()
        .map(|c| cloth::ClothBackground {
            id: c.id,
            stretch: local.as_coeffs(),
        })
        .collect();
    let m = page;
    let still = (local.as_coeffs().iter().zip(Affine::IDENTITY.as_coeffs()))
        .all(|(a, b)| (a - b).abs() < 1e-9);
    let cmd = (!still).then(|| Command::TransformShapes {
        shapes: contents.iter().map(|c| c.id).collect(),
        transform: m * local * m.inverse(),
    });
    (cmd, backgrounds)
}

/// The commands that make every object in clip frame `s` the background
/// of its cloth `cloth`, spread corner to corner over it.
pub fn cloth_background_commands(s: &Shape, page: Affine, cloth: &cloth::Cloth) -> Vec<Command> {
    let (spread, backgrounds) = spread_as_background(s, page, cloth);
    let mut cmds = vec![Command::SetEffects {
        shape: s.id,
        effects: with_backgrounds(&s.effects, &backgrounds),
    }];
    cmds.extend(spread);
    cmds
}

/// `effects` with the Cloth effect's backgrounds made `backgrounds`.
fn with_backgrounds(effects: &[Effect], backgrounds: &[cloth::ClothBackground]) -> Vec<Effect> {
    let mut effects = effects.to_vec();
    for e in effects.iter_mut() {
        if let Effect::Cloth { backgrounds: b, .. } = e {
            *b = backgrounds.to_vec();
        }
    }
    effects
}

/// The wrinkles of the Cloth effect of `s` (none without one).
pub fn cloth_wrinkles(s: &Shape) -> Vec<cloth::ClothWrinkle> {
    s.effects
        .iter()
        .find_map(|e| match e {
            Effect::Cloth { wrinkles, .. } => Some(wrinkles.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The effect node number of a cloth's first wrinkle's handle; the others
/// follow on from it.
pub const CLOTH_WRINKLE_BASE: usize = CLOTH_NODE_BASE + 80_000;

/// The most wrinkles whose handles can be taken.
pub const MAX_WRINKLES: usize = 256;

/// The most creases a cloth takes.
pub const MAX_CREASES: usize = 64;

/// The wrinkle of a cloth an effect node number stands for.
pub fn cloth_wrinkle_of(index: usize) -> Option<usize> {
    index
        .checked_sub(CLOTH_WRINKLE_BASE)
        .filter(|k| *k < MAX_WRINKLES)
}

/// Whether an effect node number stands for any of a cloth's handles that
/// are not grid points: corners and wrinkles.
pub fn is_cloth_handle(index: usize) -> bool {
    cloth_corner_of(index).is_some() || cloth_wrinkle_of(index).is_some()
}

/// The handle of each wrinkle of clip frame `s` on the page, with its
/// effect node number: the middle of its line.
pub fn wrinkle_handles(s: &Shape) -> Vec<(usize, Point)> {
    let Some(c) = cloth_shape(s) else {
        return Vec::new();
    };
    c.wrinkle_lines()
        .iter()
        .take(MAX_WRINKLES)
        .enumerate()
        .filter_map(|(w, line)| {
            let mid = middle_of(line)?;
            Some((CLOTH_WRINKLE_BASE + w, s.transform * mid))
        })
        .collect()
}

/// The creases of the Cloth effect of `s` (none without one).
pub fn cloth_creases(s: &Shape) -> Vec<cloth::ClothCrease> {
    s.effects
        .iter()
        .find_map(|e| match e {
            Effect::Cloth { creases, .. } => Some(creases.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// The lines drawn on clip frame `s`'s cloth that Draw Wrinkle or Draw
/// Crease acts on, on the page.
fn drawn_lines(s: &Shape, creases: bool) -> Vec<Vec<Point>> {
    let Some(c) = cloth_shape(s) else {
        return Vec::new();
    };
    let lines = if creases {
        c.crease_lines().to_vec()
    } else {
        c.wrinkle_lines()
    };
    lines
        .into_iter()
        .map(|l| l.into_iter().map(|q| s.transform * q).collect())
        .collect()
}

/// What of a crease a drag with Draw Crease on takes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CreasePart {
    /// Its point `i`, moved.
    Point(usize),
    /// Its stretch `i` (from point `i` to the next), bent through where
    /// the pointer has it.
    Stretch(usize),
}

/// A crease of a clip frame's cloth being changed by a drag: which, what
/// of it, and where the pointer has it on the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CreaseGrab {
    pub clip: ShapeId,
    pub crease: usize,
    pub part: CreasePart,
    pub to: Point,
}

/// A corner of a face of a clip frame's cloth being moved by a drag: which
/// face, which of its four corners, and where the pointer has it on the
/// page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceCornerGrab {
    pub clip: ShapeId,
    pub face: usize,
    pub corner: usize,
    pub to: Point,
}

/// The corners of the faces of clip frame `s`'s cloth on the page, one
/// four a face (none without creases splitting it).
pub fn face_corners_on_page(s: &Shape) -> Vec<[Point; 4]> {
    let Some(c) = cloth_shape(s) else {
        return Vec::new();
    };
    c.face_corners()
        .into_iter()
        .map(|q| q.map(|p| s.transform * p))
        .collect()
}

/// The corner of a face of clip frame `s`'s cloth within `reach` of page
/// point `p` that can be moved by hand: the nearest, one of the face under
/// the pointer first. A corner on a point of a crease is where the crease
/// puts it: dragging there moves the crease.
pub fn face_corner_at(s: &Shape, p: Point, reach: f64) -> Option<(usize, usize)> {
    let c = cloth_shape(s)?;
    let under = (s.transform.determinant().abs() > 1e-12)
        .then(|| c.face_at(s.transform.inverse() * p))
        .flatten();
    let crease_points: Vec<Point> = creases_on_page(s)
        .into_iter()
        .flat_map(|cr| cr.points)
        .collect();
    let mut best: Option<((bool, f64), usize, usize)> = None;
    for (k, four) in face_corners_on_page(s).iter().enumerate() {
        for (i, q) in four.iter().enumerate() {
            let d = (*q - p).hypot();
            if d > reach || crease_points.iter().any(|c| (*c - *q).hypot() <= reach) {
                continue;
            }
            let rank = (under != Some(k), d);
            if best.is_none_or(|(b, ..)| rank < b) {
                best = Some((rank, k, i));
            }
        }
    }
    best.map(|(_, k, i)| (k, i))
}

/// The point of closed outline `ring` nearest `p`.
pub fn nearest_on_outline(ring: &[Point], p: Point) -> Point {
    let mut best = (f64::INFINITY, p);
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let d = b - *a;
        let t = if d.hypot2() > 0.0 {
            ((p - *a).dot(d) / d.hypot2()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = *a + d * t;
        let far = (q - p).hypot();
        if far < best.0 {
            best = (far, q);
        }
    }
    best.1
}

/// Where corner grab `g` puts the corner, on the page: on its face's
/// outline, at the point nearest the pointer.
pub fn face_corner_moved(s: &Shape, g: FaceCornerGrab) -> Option<Point> {
    let c = cloth_shape(s)?;
    if s.transform.determinant().abs() < 1e-12 || g.face >= c.faces() {
        return None;
    }
    let ring = c.face_outline(g.face);
    (ring.len() >= 3).then(|| s.transform * nearest_on_outline(ring, s.transform.inverse() * g.to))
}

/// The creases of clip frame `s`'s cloth with their points and bends on
/// the page.
pub fn creases_on_page(s: &Shape) -> Vec<cloth::ClothCrease> {
    let Some(c) = cloth_shape(s) else {
        return Vec::new();
    };
    let (b, m) = (c.bounds, s.transform);
    let page = |p: Point| m * cloth::from_unit(b, p);
    cloth_creases(s)
        .into_iter()
        .map(|cr| cloth::ClothCrease {
            points: cr.points.iter().map(|p| page(*p)).collect(),
            bends: cr.bends.iter().map(|o| o.map(page)).collect(),
        })
        .collect()
}

/// The point, or failing that the stretch, of a crease of clip frame `s`'s
/// cloth within `reach` of page point `p`: the nearest.
pub fn crease_part_at(s: &Shape, p: Point, reach: f64) -> Option<(usize, CreasePart)> {
    let creases = creases_on_page(s);
    let mut best: Option<(f64, usize, CreasePart)> = None;
    for (k, c) in creases.iter().enumerate() {
        for (i, q) in c.points.iter().enumerate() {
            let d = (*q - p).hypot();
            if d <= reach && best.is_none_or(|(bd, ..)| d < bd) {
                best = Some((d, k, CreasePart::Point(i)));
            }
        }
    }
    if best.is_none() {
        for (k, c) in creases.iter().enumerate() {
            for i in 0..c.points.len().saturating_sub(1) {
                let line: Vec<Point> = (0..=16).filter_map(|j| c.at(i, j as f64 / 16.0)).collect();
                let d = distance_to_line(&line, p);
                if d <= reach && best.is_none_or(|(bd, ..)| d < bd) {
                    best = Some((d, k, CreasePart::Stretch(i)));
                }
            }
        }
    }
    best.map(|(_, k, part)| (k, part))
}

/// Crease `cr` with `part` taken to `to` (both in the same space): a point
/// moved there, or a stretch bent to pass through it halfway along.
pub fn crease_moved(cr: &cloth::ClothCrease, part: CreasePart, to: Point) -> cloth::ClothCrease {
    let mut c = cr.clone();
    match part {
        CreasePart::Point(i) => {
            if let Some(q) = c.points.get_mut(i) {
                *q = to;
            }
        }
        CreasePart::Stretch(i) => {
            if let Some(b) = c.bend_through(i, to) {
                let n = c.points.len().saturating_sub(1);
                if c.bends.len() < n {
                    c.bends.resize(n, None);
                }
                if let Some(slot) = c.bends.get_mut(i) {
                    *slot = Some(b);
                }
            }
        }
    }
    c
}

/// The creases of clip frame `s`'s cloth whose line passes within `reach`
/// of any of the page points `at`, in their order.
pub fn creases_near(s: &Shape, at: &[Point], reach: f64) -> Vec<usize> {
    let lines = drawn_lines(s, true);
    (0..lines.len())
        .filter(|&k| at.iter().any(|p| distance_to_line(&lines[k], *p) <= reach))
        .collect()
}

/// The crease of clip frame `s`'s cloth nearest the page points `at`,
/// within `reach`.
pub fn crease_near(s: &Shape, at: &[Point], reach: f64) -> Option<usize> {
    let mut best: Option<(f64, usize)> = None;
    for (k, line) in drawn_lines(s, true).iter().enumerate() {
        let d = at
            .iter()
            .map(|p| distance_to_line(line, *p))
            .fold(f64::INFINITY, f64::min);
        if d <= reach && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, k));
        }
    }
    best.map(|(_, k)| k)
}

/// The wrinkles of clip frame `s`'s cloth whose line passes within `reach`
/// of any of the page points `at`, in their order.
pub fn wrinkles_near(s: &Shape, at: &[Point], reach: f64) -> Vec<usize> {
    let Some(c) = cloth_shape(s) else {
        return Vec::new();
    };
    let lines = c.wrinkle_lines();
    (0..lines.len())
        .filter(|&k| {
            let line: Vec<Point> = lines[k].iter().map(|q| s.transform * *q).collect();
            at.iter().any(|p| distance_to_line(&line, *p) <= reach)
        })
        .collect()
}

/// The wrinkle of clip frame `s`'s cloth nearest the page points `at`,
/// within `reach`.
pub fn wrinkle_near(s: &Shape, at: &[Point], reach: f64) -> Option<usize> {
    let c = cloth_shape(s)?;
    let mut best: Option<(f64, usize)> = None;
    for (k, line) in c.wrinkle_lines().iter().enumerate() {
        let line: Vec<Point> = line.iter().map(|q| s.transform * *q).collect();
        let d = at
            .iter()
            .map(|p| distance_to_line(&line, *p))
            .fold(f64::INFINITY, f64::min);
        if d <= reach && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, k));
        }
    }
    best.map(|(_, k)| k)
}

/// How far `p` lies from the line through `line`'s points.
fn distance_to_line(line: &[Point], p: Point) -> f64 {
    let mut best = line.first().map_or(f64::INFINITY, |q| (*q - p).hypot());
    for w in line.windows(2) {
        let (a, b) = (w[0], w[1]);
        let ab = b - a;
        let len2 = ab.hypot2();
        let f = if len2 > 1e-18 {
            ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        best = best.min((a + ab * f - p).hypot());
    }
    best
}

/// Whether page point `p` lies on clip frame `s`: inside its frame's
/// outline.
fn on_clip_frame(s: &Shape, p: Point) -> bool {
    use tracedraw_core::geometry::Shape as _;
    let Some(outline) = cloth::frame_outline(s) else {
        return false;
    };
    let local = s.transform.inverse() * p;
    outline.contains(local)
}

/// The points of `line` that keep it within `tol` of where it runs
/// (Douglas-Peucker): the first and last always.
pub fn simplify(line: &[Point], tol: f64) -> Vec<Point> {
    if line.len() < 3 {
        return line.to_vec();
    }
    let mut keep = vec![false; line.len()];
    keep[0] = true;
    keep[line.len() - 1] = true;
    let mut todo = vec![(0usize, line.len() - 1)];
    while let Some((a, b)) = todo.pop() {
        let (pa, pb) = (line[a], line[b]);
        let ab = pb - pa;
        let len = ab.hypot();
        let mut far = (0.0, a);
        for (i, p) in line.iter().enumerate().take(b).skip(a + 1) {
            let d = if len > 1e-12 {
                (ab.cross(*p - pa) / len).abs()
            } else {
                (*p - pa).hypot()
            };
            if d > far.0 {
                far = (d, i);
            }
        }
        if far.0 > tol {
            keep[far.1] = true;
            todo.push((a, far.1));
            todo.push((far.1, b));
        }
    }
    line.iter()
        .zip(keep)
        .filter(|(_, k)| *k)
        .map(|(p, _)| *p)
        .collect()
}

/// The point half way along a line of points.
fn middle_of(line: &[Point]) -> Option<Point> {
    let total: f64 = line.windows(2).map(|w| (w[1] - w[0]).hypot()).sum();
    let mut run = 0.0;
    for w in line.windows(2) {
        let d = (w[1] - w[0]).hypot();
        if run + d >= total / 2.0 && d > 0.0 {
            return Some(w[0].lerp(w[1], (total / 2.0 - run) / d));
        }
        run += d;
    }
    line.first().copied()
}

/// The effects of clip frame `s` with wrinkle `k` moved by `d` (in the clip
/// frame's space). None without a cloth or such a wrinkle.
pub fn move_cloth_wrinkle(s: &Shape, k: usize, d: Vec2) -> Option<Vec<Effect>> {
    let c = cloth_shape(s)?;
    let b = c.bounds;
    let (w, h) = (b.width().max(1e-9), b.height().max(1e-9));
    let mut effects = s.effects.clone();
    for ef in effects.iter_mut() {
        if let Effect::Cloth { wrinkles, .. } = ef {
            for p in wrinkles.get_mut(k)?.points.iter_mut() {
                *p += Vec2::new(d.x / w, d.y / h);
            }
        }
    }
    Some(effects)
}

/// How far outside its corner a corner handle lies, in screen pixels,
/// for a pick distance of `pick_px`: past twice the pick distance, so
/// the handle and a node on the corner are never both under the pointer.
pub fn corner_handle_offset_px(pick_px: f64) -> f64 {
    (2.0 * pick_px + 14.0).max(30.0)
}

/// Which way corner `k` of cloth `c` points out of the cloth, as a page
/// direction for clip frame transform `m`: away from the grid point
/// diagonally inside it (from the middle of the corners on a cloth of one
/// row or column). A concave corner points out too.
fn corner_outward(c: &cloth::Cloth, m: Affine, k: usize) -> Vec2 {
    let (cols, rows) = (c.cols as usize, c.rows as usize);
    let w = cols + 1;
    let corner = m * c.corners[k];
    let middle = {
        let q = c.corners.map(|p| m * p);
        Point::new(
            (q[0].x + q[1].x + q[2].x + q[3].x) / 4.0,
            (q[0].y + q[1].y + q[2].y + q[3].y) / 4.0,
        )
    };
    let inside = if cols >= 2 && rows >= 2 {
        let diag = [
            w + 1,
            w + cols - 1,
            (rows - 1) * w + cols - 1,
            (rows - 1) * w + 1,
        ];
        c.grid().get(diag[k]).map(|p| m * *p).unwrap_or(middle)
    } else {
        middle
    };
    let d = corner - inside;
    let n = d.hypot();
    if n > 1e-9 {
        return d / n;
    }
    let d = corner - middle;
    let n = d.hypot();
    if n > 1e-9 {
        d / n
    } else {
        Vec2::new(-1.0, -1.0) / 2f64.sqrt()
    }
}

/// The corner handles of clip frame `s` on the page, each `out` page
/// units outside its corner as on an unseen outline round the frame: its
/// effect node number, where the handle lies and its corner. They lie off
/// the frame's nodes, so the Pick and Shape tools both take them without
/// one getting in the way of the other.
pub fn corner_handle_points(s: &Shape, out: f64) -> Vec<(usize, Point, Point)> {
    let Some(c) = cloth_shape(s) else {
        return Vec::new();
    };
    (0..4)
        .map(|k| {
            let corner = s.transform * c.corners[k];
            let h = corner + corner_outward(&c, s.transform, k) * out;
            (CLOTH_CORNER_BASE + k, h, corner)
        })
        .collect()
}

/// For each corner of cloth `c`, the next grid point along each of the two
/// sides that meet there: which way the sides leave the corner, to draw
/// its handle as a set square along them.
pub fn corner_arms(c: &cloth::Cloth) -> [(Point, Point); 4] {
    let grid = c.grid();
    let (cols, rows) = (c.cols as usize, c.rows as usize);
    let w = cols + 1;
    let at = |k: usize, fallback: Point| grid.get(k).copied().unwrap_or(fallback);
    let q = c.corners;
    [
        (at(1, q[1]), at(w, q[3])),
        (
            at(rows.min(1) * w + cols, q[2]),
            at(cols.saturating_sub(1), q[0]),
        ),
        (
            at((rows - rows.min(1)) * w + cols, q[1]),
            at(rows * w + cols.saturating_sub(1), q[3]),
        ),
        (at(rows * w + 1, q[2]), at((rows - rows.min(1)) * w, q[0])),
    ]
}
/// The effects of clip frame `s` with corner `k` of its cloth moved by
/// `d` (in the clip frame's space) and taken onto the frame's outline;
/// the other corners stay where they are. None without a cloth.
pub fn move_cloth_corner(s: &Shape, k: usize, d: Vec2) -> Option<Vec<Effect>> {
    let c = cloth_shape(s)?;
    let mut put = c.corners;
    *put.get_mut(k)? += d;
    let unit = put.map(|p| cloth::to_unit(c.bounds, p));
    // Where the outline takes them: kept so, they are drawn where they lie.
    let (_, cols, rows, _, _) = cloth_of(s)?;
    let laid = cloth::of_clip_frame(s, cols, rows, &[], Some(&unit), &[], &[], &[], &[])?;
    let unit = laid.corners.map(|p| cloth::to_unit(c.bounds, p));
    let mut effects = s.effects.clone();
    for e in effects.iter_mut() {
        if let Effect::Cloth { corners, .. } = e {
            *corners = Some(unit);
        }
    }
    Some(effects)
}

impl App {
    /// The corner handles of cloth clip frame `s` on the page, as the
    /// tools take and draw them: its effect node number, where the handle
    /// lies and its corner. Each lies outside its corner as on an unseen
    /// outline round the frame, never under the pointer together with a
    /// node of the frame or a handle of the selection box: it is taken
    /// further out until it is clear of them.
    pub fn cloth_corner_handles(&self, s: &Shape) -> Vec<(usize, Point, Point)> {
        if !self.settings.cloth_tools || cloth_of(s).is_none() {
            return Vec::new();
        }
        let clear = self.handle_clearance(s);
        corner_handle_points(s, 1.0)
            .into_iter()
            .map(|(i, one, corner)| (i, clear(corner, one - corner), corner))
            .collect()
    }

    /// Where a handle of cloth clip frame `s` lies for a point `from` on its
    /// outline and the page direction `dir` out of it: past `from` along
    /// `dir`, [`corner_handle_offset_px`] on screen and further while a node
    /// of the frame or a handle of the selection box is in the way.
    fn handle_clearance(&self, s: &Shape) -> impl Fn(Point, Vec2) -> Point + '_ {
        use tracedraw_core::geometry::PathEl;
        let zoom = self.view.zoom.max(1e-6) as f64;
        let pick = self.settings.nodes.pick_px();
        let reach = f64::from(self.handle_reach());
        let nodes: Vec<egui::Pos2> = s
            .page_path()
            .elements()
            .iter()
            .filter_map(|e| match e {
                PathEl::MoveTo(p) | PathEl::LineTo(p) => Some(*p),
                PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => Some(*p),
                PathEl::ClosePath => None,
            })
            .map(|p| self.view.to_screen(p))
            .collect();
        let boxes: Vec<egui::Pos2> = self
            .selection_bounds()
            .map(|b| self.handle_positions(b).iter().map(|(_, p)| *p).collect())
            .unwrap_or_default();
        const STEP: f64 = 4.0;
        const FARTHEST: f64 = 200.0;
        move |from: Point, dir: Vec2| {
            let n = dir.hypot();
            let dir = if n > 1e-12 {
                dir / n
            } else {
                Vec2::new(0.0, -1.0)
            };
            let mut px = corner_handle_offset_px(pick);
            loop {
                let h = from + dir * (px / zoom);
                let at = self.view.to_screen(h);
                let near = |q: &egui::Pos2, clear: f64| f64::from(q.distance(at)) < clear;
                let blocked = nodes.iter().any(|q| near(q, 2.0 * pick + 4.0))
                    || boxes.iter().any(|q| near(q, reach + pick + 4.0));
                if !blocked || px >= FARTHEST {
                    return h;
                }
                px += STEP;
            }
        }
    }

    /// Where a drag of effect node `index` of `s` moves from, on the page:
    /// for a cloth's corner handle its corner (kept at the offset
    /// it had from the pointer when taken, however the handle turns round
    /// it), any other node where the effect has it.
    pub fn live_effect_point(&self, s: &Shape, index: usize) -> Option<Point> {
        if let Some(k) = cloth_corner_of(index) {
            return self.cloth_corner_handles(s).get(k).map(|h| h.2);
        }
        if cloth_wrinkle_of(index).is_some() {
            return wrinkle_handles(s)
                .into_iter()
                .find(|h| h.0 == index)
                .map(|h| h.1);
        }
        crate::interaction2::effect_point(s, index)
    }
}
/// The inner grid points of the cloth of `s` on the page, with their
/// effect node numbers: the points that can be pulled (the edge ones lie
/// on the frame's outline, moved with the frame).
pub fn cloth_nodes(s: &Shape) -> Vec<(usize, Point)> {
    let Some(c) = cloth_shape(s) else {
        return Vec::new();
    };
    let w = c.cols as usize + 1;
    c.grid()
        .into_iter()
        .enumerate()
        .filter(|(k, _)| {
            let (col, row) = (k % w, k / w);
            col > 0 && row > 0 && col < c.cols as usize && row < c.rows as usize
        })
        .map(|(k, p)| (CLOTH_NODE_BASE + k, s.transform * p))
        .collect()
}

/// Add the drag `d` (in the clip frame's space) to cloth grid point `k`.
pub fn pull_cloth_node(effects: &mut [Effect], k: usize, d: Vec2) {
    for e in effects.iter_mut() {
        if let Effect::Cloth {
            cols, rows, moves, ..
        } = e
        {
            if !cloth::moves_fit(moves, *cols, *rows) {
                *moves = vec![Vec2::ZERO; cloth::grid_len(*cols, *rows)];
            }
            if let Some(m) = moves.get_mut(k) {
                *m += d;
            }
            return;
        }
    }
}

/// The command that fits the contents of clip frame `s` onto its cloth
/// `cloth` as the clip frame bar's Fit Contents `mode` says, None when
/// there is nothing to move. `page` takes the clip frame's space to the
/// page (its own transform and those of the groups holding it).
pub fn cloth_fit_command(
    s: &Shape,
    page: Affine,
    cloth: &cloth::Cloth,
    mode: crate::ui::clip_bar::FitContents,
) -> Option<Command> {
    use crate::ui::clip_bar::FitContents;
    let ShapeKind::ClipFrame { contents, .. } = &s.kind else {
        return None;
    };
    let placed = contents
        .iter()
        .map(|c| c.bounds())
        .reduce(|a, b| a.union(b))?;
    let fit = match mode {
        FitContents::Center => cloth::ClothFit::Center,
        FitContents::FitProportionally => cloth::ClothFit::Fit,
        FitContents::FillProportionally => cloth::ClothFit::Fill,
        FitContents::Stretch => cloth::ClothFit::Stretch,
    };
    let target = cloth::fit_target(cloth, placed, fit);
    // Worked out in the clip frame's space, given on the page.
    let local = cloth::box_to_box(placed, target);
    let t = page * local * page.inverse();
    let ids: Vec<ShapeId> = contents.iter().map(|c| c.id).collect();
    let still = (local.as_coeffs().iter().zip(Affine::IDENTITY.as_coeffs()))
        .all(|(a, b)| (a - b).abs() < 1e-9);
    (!still).then_some(Command::TransformShapes {
        shapes: ids,
        transform: t,
    })
}

/// The undo label of the step that holds objects on a cloth moved while
/// they are dragged (undone at each step of the drag and at its end).
const CLOTH_MOVE_LABEL: &str = "Move";

impl App {
    /// The cloth clip frame every selected object lies in (inside its
    /// contents, at any depth, the nearest cloth holding it), None when
    /// any of them lies on a layer or they lie on different cloths.
    pub fn cloth_under_selection(&self) -> Option<ShapeId> {
        let doc = self.doc();
        let mut clip = None;
        for id in self.selection.iter() {
            if doc.shape(*id).is_ok() {
                return None;
            }
            let ancestors = doc.ancestors(*id);
            let c = ancestors
                .iter()
                .rev()
                .find(|a| doc.find_shape(**a).is_some_and(|s| cloth_of(s).is_some()))?;
            if clip.is_some_and(|x| x != *c) {
                return None;
            }
            clip = Some(*c);
        }
        clip
    }

    /// A move of objects on a cloth, one step of the pointer: the drawing
    /// holds them moved as far as the pointer has gone (the step before
    /// undone), so the cloth bends them where they are now and the picture
    /// of the cloth's part comes at once (see `effect_drag_preview`).
    pub fn cloth_live_move_step(&mut self) {
        let crate::app::Drag::Move { total, .. } = &self.drag else {
            return;
        };
        let total = *total;
        let clip = match self.cloth_move_live {
            Some((clip, applied)) => {
                if (applied - total).hypot() < 1e-9 {
                    return;
                }
                clip
            }
            None => match self.cloth_under_selection() {
                Some(clip) => clip,
                None => return,
            },
        };
        self.undo_cloth_live_move();
        self.cloth_move_live = Some((clip, Vec2::ZERO));
        if total.hypot() < 1e-9 {
            return;
        }
        let cmd = Command::TransformShapes {
            shapes: self.selection.to_vec(),
            transform: Affine::translate(total),
        };
        match self.engine.run_batch(CLOTH_MOVE_LABEL, &[cmd]) {
            Ok(_) => self.cloth_move_live = Some((clip, total)),
            Err(e) => self.status = e.to_string(),
        }
    }

    /// The move shown on a cloth while its objects were dragged, taken
    /// back (the drag ended or was cancelled); nothing when none is shown.
    pub fn cloth_live_move_drop(&mut self) {
        self.undo_cloth_live_move();
        if let Some((clip, _)) = self.cloth_move_live.take() {
            self.hold_cloth_picture(clip, None);
        }
    }

    /// Keep drawing the quick picture of cloth `clip` (and of `beside`)
    /// after a drag that changed it, until the page's picture shows the
    /// change (see `effect_drag_preview`).
    pub fn hold_cloth_picture(
        &self,
        clip: ShapeId,
        beside: Option<tracedraw_core::geometry::Rect>,
    ) {
        self.effect_preview_hold
            .set(Some((clip, beside, web_time::Instant::now())));
    }

    fn undo_cloth_live_move(&mut self) {
        if let Some((_, applied)) = self.cloth_move_live {
            if applied.hypot() >= 1e-9 && self.engine.undo_label() == Some(CLOTH_MOVE_LABEL) {
                let _ = self.engine.undo();
            }
        }
    }

    fn set_clip_effects(
        &mut self,
        clip: ShapeId,
        label: &'static str,
        f: impl FnOnce(&mut Vec<Effect>),
    ) {
        let Some(s) = self.doc().find_shape(clip) else {
            return;
        };
        let mut effects = s.effects.clone();
        f(&mut effects);
        if effects == s.effects {
            return;
        }
        if let Err(e) = self.engine.run_batch(
            label,
            &[Command::SetEffects {
                shape: clip,
                effects,
            }],
        ) {
            self.status = e.to_string();
        }
        self.selected_effect_node = None;
    }

    /// The clip frame lies on a cloth: columns, rows, whether any point
    /// is pulled and whether its corners were put by hand.
    pub fn clip_cloth(&self, clip: ShapeId) -> Option<(u8, u8, bool, bool)> {
        let s = self.doc().find_shape(clip)?;
        let (_, cols, rows, moves, corners) = cloth_of(s)?;
        Some((
            cols,
            rows,
            moves.iter().any(|m| *m != Vec2::ZERO),
            corners.is_some(),
        ))
    }

    /// Automatic Corners: the cloth chooses its corners on its own again.
    pub fn auto_clip_cloth_corners(&mut self, clip: ShapeId) {
        self.set_clip_effects(clip, "Automatic Cloth Corners", |effects| {
            for e in effects.iter_mut() {
                if let Effect::Cloth { corners, .. } = e {
                    *corners = None;
                }
            }
        });
    }

    /// Cloth on: the contents lie on the frame's outline, on a grid of
    /// [`cloth::DEFAULT_CELLS`] a side; off: they are flat again (the
    /// pulls go with it).
    ///
    /// Turned on, the contents become its background, spread corner to
    /// corner over it (one undo step with it); what is put in later is a
    /// sticker, keeping its size and place.
    pub fn toggle_clip_cloth(&mut self, clip: ShapeId) {
        if self.clip_cloth(clip).is_some() {
            self.set_clip_effects(clip, "Cloth", |effects| {
                effects.retain(|e| !matches!(e, Effect::Cloth { .. }));
            });
            return;
        }
        let Some(s) = self.doc().find_shape(clip) else {
            return;
        };
        // On the page: the clip frame may lie in a group.
        let page = self
            .doc()
            .shape_on_page(clip)
            .map(|p| p.transform)
            .unwrap_or(s.transform);
        let mut on = s.clone();
        on.effects.push(Effect::Cloth {
            cols: cloth::DEFAULT_CELLS,
            rows: cloth::DEFAULT_CELLS,
            moves: Vec::new(),
            corners: None,
            wrinkles: Vec::new(),
            creases: Vec::new(),
            faces: Vec::new(),
            face_corners: Vec::new(),
            backgrounds: Vec::new(),
        });
        let commands = match cloth_shape(&on) {
            Some(c) => cloth_background_commands(&on, page, &c),
            None => vec![Command::SetEffects {
                shape: clip,
                effects: on.effects,
            }],
        };
        if let Err(e) = self.engine.run_batch("Cloth", &commands) {
            self.status = e.to_string();
        }
        self.selected_effect_node = None;
    }

    /// The cloth's grid made `cols` x `rows`, its pulls carried over.
    pub fn set_clip_cloth_cells(&mut self, clip: ShapeId, cols: u8, rows: u8) {
        let (cols, rows) = (cloth::clamp_cells(cols), cloth::clamp_cells(rows));
        self.set_clip_effects(clip, "Cloth Grid", |effects| {
            for e in effects.iter_mut() {
                if let Effect::Cloth {
                    cols: c,
                    rows: r,
                    moves,
                    ..
                } = e
                {
                    *moves = cloth::resample_moves(moves, *c, *r, cols, rows);
                    *c = cols;
                    *r = rows;
                }
            }
        });
    }

    /// The wrinkle of the clip frame's cloth the wrinkle settings act on:
    /// the one whose handle was clicked, else the last drawn. Its number,
    /// width and strength.
    pub fn clip_cloth_wrinkle(&self, clip: ShapeId) -> Option<(usize, f64, f64)> {
        let wrinkles = cloth_wrinkles(self.doc().find_shape(clip)?);
        let chosen = self
            .selected_effect_node
            .filter(|(id, _)| *id == clip)
            .and_then(|(_, i)| cloth_wrinkle_of(i))
            .filter(|k| *k < wrinkles.len());
        let k = chosen.or(wrinkles.len().checked_sub(1))?;
        let w = wrinkles.get(k)?;
        Some((k, w.width, w.strength))
    }

    /// Wrinkle `k` of the clip frame's cloth given `width` and `strength`.
    pub fn set_clip_cloth_wrinkle(&mut self, clip: ShapeId, k: usize, width: f64, strength: f64) {
        let chosen = self.selected_effect_node;
        self.set_clip_effects(clip, "Cloth Wrinkle", |effects| {
            for e in effects.iter_mut() {
                if let Effect::Cloth { wrinkles, .. } = e {
                    if let Some(w) = wrinkles.get_mut(k) {
                        w.width = width.clamp(0.005, 0.5);
                        w.strength = strength.clamp(0.0, cloth::WRINKLE_MAX_STRENGTH);
                    }
                }
            }
        });
        // Still the one the settings act on.
        self.selected_effect_node = chosen;
    }

    /// A wrinkle drawn through the page points `stroke` on the clip
    /// frame's cloth, as wide and as strong as the one the settings act
    /// on (the defaults for the first).
    pub fn add_clip_cloth_wrinkle(&mut self, clip: ShapeId, stroke: &[Point]) {
        let Some(s) = self.doc().find_shape(clip) else {
            return;
        };
        let Some(c) = cloth_shape(s) else {
            return;
        };
        let inv = s.transform.inverse();
        // As few points as keep the line within a pixel or so of the one
        // drawn: lighter to keep and to bend the contents by.
        let tol = 1.5 / self.view.zoom.max(1e-6) as f64;
        let stroke = simplify(stroke, tol);
        let points: Vec<Point> = stroke
            .iter()
            .map(|p| cloth::to_unit(c.bounds, inv * *p))
            .collect();
        if points.len() < 2 {
            return;
        }
        let (width, strength) = self
            .clip_cloth_wrinkle(clip)
            .map(|(_, w, st)| (w, st))
            .unwrap_or((cloth::WRINKLE_WIDTH, cloth::WRINKLE_STRENGTH));
        let mut added = None;
        self.set_clip_effects(clip, "Draw Cloth Wrinkle", |effects| {
            for e in effects.iter_mut() {
                if let Effect::Cloth { wrinkles, .. } = e {
                    if wrinkles.len() < MAX_WRINKLES {
                        wrinkles.push(cloth::ClothWrinkle {
                            points: points.clone(),
                            width,
                            strength,
                        });
                        added = Some(wrinkles.len() - 1);
                    }
                }
            }
        });
        // The new one is the one the settings act on.
        self.selected_effect_node = added.map(|k| (clip, CLOTH_WRINKLE_BASE + k));
    }

    /// Wrinkle `k` taken off the clip frame's cloth.
    pub fn remove_clip_cloth_wrinkle(&mut self, clip: ShapeId, k: usize) {
        self.remove_clip_cloth_wrinkles(clip, &[k]);
    }

    /// The wrinkles `ks` taken off the clip frame's cloth, in one step
    /// (none: nothing done).
    pub fn remove_clip_cloth_wrinkles(&mut self, clip: ShapeId, ks: &[usize]) {
        if ks.is_empty() {
            return;
        }
        self.set_clip_effects(clip, "Remove Cloth Wrinkle", |effects| {
            for e in effects.iter_mut() {
                if let Effect::Cloth { wrinkles, .. } = e {
                    let mut k = 0;
                    wrinkles.retain(|_| {
                        k += 1;
                        !ks.contains(&(k - 1))
                    });
                }
            }
        });
    }

    /// Remove Wrinkles: every wrinkle taken off the clip frame's cloth.
    pub fn clear_clip_cloth_wrinkles(&mut self, clip: ShapeId) {
        self.set_clip_effects(clip, "Remove Cloth Wrinkles", |effects| {
            for e in effects.iter_mut() {
                if let Effect::Cloth { wrinkles, .. } = e {
                    wrinkles.clear();
                }
            }
        });
    }

    /// Draw Wrinkle on or off for the clip frame: while on, a drag over the
    /// canvas draws a wrinkle on its cloth.
    pub fn toggle_cloth_wrinkle_drawing(&mut self, clip: ShapeId) {
        self.toggle_cloth_drawing(clip, false);
    }

    /// Draw Crease on or off for the clip frame: while on, a drag over the
    /// canvas draws a crease on its cloth.
    pub fn toggle_cloth_crease_drawing(&mut self, clip: ShapeId) {
        self.toggle_cloth_drawing(clip, true);
    }

    /// Whether Draw Crease (`creases`) or Draw Wrinkle is on for `clip`.
    pub fn cloth_drawing(&self, clip: ShapeId, creases: bool) -> bool {
        self.cloth_wrinkle_drawing == Some(clip) && self.cloth_drawing_creases == creases
    }

    fn toggle_cloth_drawing(&mut self, clip: ShapeId, creases: bool) {
        let on = self.cloth_drawing(clip, creases);
        self.finish_cloth_pen();
        self.cloth_face_menu = None;
        self.cloth_wrinkle_drawing = (!on).then_some(clip);
        self.cloth_drawing_creases = creases;
        self.cloth_wrinkle_stroke.clear();
        self.cloth_wrinkle_erase = None;
        self.cloth_crease_grab = None;
        self.cloth_corner_grab = None;
    }

    /// Draw Wrinkle or Draw Crease turned off, the stroke being drawn
    /// dropped; a crease being drawn with the pen is finished first (when
    /// it has two points or more).
    pub fn stop_cloth_wrinkle_drawing(&mut self) {
        self.finish_cloth_pen();
        self.cloth_face_menu = None;
        self.cloth_wrinkle_drawing = None;
        self.cloth_drawing_creases = false;
        self.cloth_wrinkle_stroke.clear();
        self.cloth_wrinkle_erase = None;
        self.cloth_crease_grab = None;
        self.cloth_corner_grab = None;
    }

    /// The crease being drawn with the pen added to the cloth, when it has
    /// two points or more, and the pen ready for the next one.
    pub fn finish_cloth_pen(&mut self) {
        let points = std::mem::take(&mut self.cloth_pen);
        let bends = std::mem::take(&mut self.cloth_pen_bends);
        self.cloth_pen_out = None;
        if let (Some(clip), true) = (self.cloth_wrinkle_drawing, points.len() >= 2) {
            self.add_clip_cloth_pen_crease(clip, &points, &bends);
        }
    }

    /// The crease being drawn with the pen dropped (Esc).
    pub fn cancel_cloth_pen(&mut self) {
        self.cloth_pen.clear();
        self.cloth_pen_bends.clear();
        self.cloth_pen_out = None;
    }

    /// The last point of the crease being drawn with the pen taken back
    /// (Backspace).
    pub fn cloth_pen_back(&mut self) {
        self.cloth_pen.pop();
        self.cloth_pen_bends
            .truncate(self.cloth_pen.len().saturating_sub(1));
        self.cloth_pen_out = None;
    }

    /// A point added to the crease being drawn with the pen at page point
    /// `p` (none within `same` of the last one): the stretch to it bent by
    /// the handle the last point was dragged out with, if any.
    fn cloth_pen_add(&mut self, p: Point, same: f64) {
        if let Some(&last) = self.cloth_pen.last() {
            if (p - last).hypot() <= same {
                return;
            }
            self.cloth_pen_bends
                .push(self.cloth_pen_out.map(|d| last + d));
        }
        self.cloth_pen.push(p);
        self.cloth_pen_out = None;
    }

    /// A crease through the page points `points`, the stretches between
    /// them bent by the page control points `bends` (none: straight), on
    /// the clip frame's cloth.
    pub fn add_clip_cloth_pen_crease(
        &mut self,
        clip: ShapeId,
        points: &[Point],
        bends: &[Option<Point>],
    ) {
        let Some(s) = self.doc().find_shape(clip) else {
            return;
        };
        let Some(c) = cloth_shape(s) else {
            return;
        };
        if points.len() < 2 || s.transform.determinant().abs() < 1e-12 {
            return;
        }
        let inv = s.transform.inverse();
        let unit = |p: Point| cloth::to_unit(c.bounds, inv * p);
        let crease = cloth::ClothCrease {
            points: points.iter().map(|p| unit(*p)).collect(),
            bends: if bends.iter().any(Option::is_some) {
                bends.iter().map(|o| o.map(unit)).collect()
            } else {
                Vec::new()
            },
        };
        self.set_clip_effects(clip, "Draw Cloth Crease", |effects| {
            for e in effects.iter_mut() {
                if let Effect::Cloth { creases, .. } = e {
                    if creases.len() < MAX_CREASES {
                        creases.push(crease.clone());
                    }
                }
            }
        });
    }

    /// Face `face` of the clip frame's cloth given `name` (none: its name
    /// taken away), one undo step. A name belongs to one face: another
    /// face that had it loses it; so do names of faces the creases no
    /// longer make.
    pub fn set_clip_cloth_face_name(
        &mut self,
        clip: ShapeId,
        face: usize,
        name: Option<cloth::FaceName>,
    ) {
        let Some(c) = self.doc().find_shape(clip).and_then(cloth_shape) else {
            return;
        };
        let Some(mid) = c.face_middle(face) else {
            return;
        };
        let (b, at) = (c.bounds, cloth::to_unit(c.bounds, mid));
        let keep = |n: &cloth::ClothFaceName| {
            let on = c.face_at(cloth::from_unit(b, n.at));
            on.is_some() && on != Some(face) && Some(n.name) != name
        };
        self.set_clip_effects(clip, "Name Cloth Face", |effects| {
            for e in effects.iter_mut() {
                if let Effect::Cloth { faces, .. } = e {
                    faces.retain(|n| keep(n));
                    if let Some(name) = name {
                        faces.push(cloth::ClothFaceName { at, name });
                    }
                }
            }
        });
    }

    /// Every face of the clip frame's cloth with no name given the one the
    /// cloth suggests, one undo step.
    pub fn use_clip_cloth_face_guesses(&mut self, clip: ShapeId) {
        let Some(s) = self.doc().find_shape(clip) else {
            return;
        };
        let Some(c) = cloth_shape(s) else {
            return;
        };
        let added: Vec<cloth::ClothFaceName> = face_labels(s)
            .iter()
            .filter_map(|l| {
                let name = l.guess?;
                Some(cloth::ClothFaceName {
                    at: cloth::to_unit(c.bounds, c.face_middle(l.face)?),
                    name,
                })
            })
            .collect();
        if added.is_empty() {
            return;
        }
        self.set_clip_effects(clip, "Name Cloth Faces", |effects| {
            for e in effects.iter_mut() {
                if let Effect::Cloth { faces, .. } = e {
                    faces.extend(added.iter().copied());
                }
            }
        });
    }

    /// The menu naming a face of a cloth, opened by a click on its label
    /// while Draw Crease is on: the names of a box's sides, No Name, and
    /// Use Suggested Names when the cloth suggests any. A click elsewhere
    /// or Esc closes it.
    pub fn cloth_face_menu_ui(&mut self, ui: &egui::Ui) {
        let Some(menu) = self.cloth_face_menu else {
            return;
        };
        let Some(s) = self.doc().find_shape(menu.clip).cloned() else {
            self.cloth_face_menu = None;
            return;
        };
        if !self.cloth_drawing(menu.clip, true) {
            self.cloth_face_menu = None;
            return;
        }
        let labels = face_labels(&s);
        let Some(label) = labels.iter().find(|l| l.face == menu.face).copied() else {
            self.cloth_face_menu = None;
            return;
        };
        let any_guess = labels.iter().any(|l| l.guess.is_some());
        let mut chosen: Option<Option<cloth::FaceName>> = None;
        let mut guesses = false;
        let shown = egui::Area::new(egui::Id::new("cloth_face_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(menu.at)
            .show(ui.ctx(), |ui| {
                egui::Frame::menu(ui.style()).show(ui, |ui| {
                    for n in cloth::FaceName::ALL {
                        let on = label.name == Some(n);
                        if ui
                            .selectable_label(on, crate::i18n::tr(face_name_key(n)))
                            .clicked()
                        {
                            chosen = Some(Some(n));
                        }
                    }
                    ui.separator();
                    if ui.button(crate::i18n::tr("clip.cloth_face_none")).clicked() {
                        chosen = Some(None);
                    }
                    if any_guess
                        && ui
                            .button(crate::i18n::tr("clip.cloth_face_guesses"))
                            .clicked()
                    {
                        guesses = true;
                    }
                });
            });
        if let Some(name) = chosen {
            self.cloth_face_menu = None;
            self.set_clip_cloth_face_name(menu.clip, menu.face, name);
        } else if guesses {
            self.cloth_face_menu = None;
            self.use_clip_cloth_face_guesses(menu.clip);
        } else if menu.fresh {
            // The click that opened it is not a click elsewhere.
            if let Some(m) = self.cloth_face_menu.as_mut() {
                m.fresh = false;
            }
        } else if shown.response.clicked_elsewhere()
            || ui.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.cloth_face_menu = None;
        }
    }

    /// The drag `g` done: a point of a crease moved, or a stretch bent.
    pub fn move_clip_cloth_crease(&mut self, g: CreaseGrab) {
        let Some(s) = self.doc().find_shape(g.clip) else {
            return;
        };
        let Some(c) = cloth_shape(s) else {
            return;
        };
        if s.transform.determinant().abs() < 1e-12 {
            return;
        }
        let to = cloth::to_unit(c.bounds, s.transform.inverse() * g.to);
        self.set_clip_effects(g.clip, "Edit Cloth Crease", |effects| {
            for e in effects.iter_mut() {
                if let Effect::Cloth { creases, .. } = e {
                    if let Some(cr) = creases.get_mut(g.crease) {
                        *cr = crease_moved(cr, g.part, to);
                    }
                }
            }
        });
    }

    /// The drag `g` done: a corner of a face of the cloth moved along the
    /// face's outline, the face's other corners kept where they are.
    pub fn move_clip_cloth_face_corner(&mut self, g: FaceCornerGrab) {
        let Some(s) = self.doc().find_shape(g.clip) else {
            return;
        };
        let Some(c) = cloth_shape(s) else {
            return;
        };
        let (Some(four), Some(mid), Some(to)) = (
            c.face_corners().get(g.face).copied(),
            c.face_middle(g.face),
            face_corner_moved(s, g),
        ) else {
            return;
        };
        if g.corner >= 4 {
            return;
        }
        let b = c.bounds;
        let mut four = four;
        four[g.corner] = s.transform.inverse() * to;
        let put = cloth::ClothFaceCorners {
            at: cloth::to_unit(b, mid),
            corners: four.map(|p| cloth::to_unit(b, p)),
        };
        let on = |f: &cloth::ClothFaceCorners| c.face_at(cloth::from_unit(b, f.at)) == Some(g.face);
        self.set_clip_effects(g.clip, "Move Cloth Face Corner", |effects| {
            for e in effects.iter_mut() {
                if let Effect::Cloth { face_corners, .. } = e {
                    face_corners.retain(|f| !on(f));
                    face_corners.push(put);
                }
            }
        });
    }

    /// Face `face` of the clip frame's cloth back to the corners it chooses
    /// on its own, one undo step (nothing when none were put by hand).
    pub fn reset_clip_cloth_face_corners(&mut self, clip: ShapeId, face: usize) {
        let Some(s) = self.doc().find_shape(clip) else {
            return;
        };
        let Some(c) = cloth_shape(s) else {
            return;
        };
        let b = c.bounds;
        let on = |f: &cloth::ClothFaceCorners| c.face_at(cloth::from_unit(b, f.at)) == Some(face);
        if !cloth_face_corners(s).iter().any(on) {
            return;
        }
        self.set_clip_effects(clip, "Reset Cloth Face Corners", |effects| {
            for e in effects.iter_mut() {
                if let Effect::Cloth { face_corners, .. } = e {
                    face_corners.retain(|f| !on(f));
                }
            }
        });
    }

    /// Stretch `i` of crease `k` of the clip frame's cloth made straight.
    pub fn straighten_clip_cloth_crease(&mut self, clip: ShapeId, k: usize, i: usize) {
        self.set_clip_effects(clip, "Straighten Cloth Crease", |effects| {
            for e in effects.iter_mut() {
                if let Effect::Cloth { creases, .. } = e {
                    if let Some(slot) = creases.get_mut(k).and_then(|c| c.bends.get_mut(i)) {
                        *slot = None;
                    }
                    if let Some(c) = creases.get_mut(k) {
                        if c.bends.iter().all(Option::is_none) {
                            c.bends.clear();
                        }
                    }
                }
            }
        });
    }

    /// The cloth the selected objects lie on, and whether they are all its
    /// background (each one, or a group holding it); None when they do not
    /// all lie on one cloth.
    ///
    /// Asked each frame while the clip frame bar may show: objects on a
    /// layer answer at once, and each nested one costs one walk of the
    /// drawing (a large selection none).
    pub fn selection_cloth_role(&self) -> Option<(ShapeId, bool)> {
        let (clip, units) = self.selection_cloth_units()?;
        let doc = self.doc();
        let backgrounds = cloth_backgrounds(doc.find_shape(clip)?);
        let all = units.iter().all(|u| {
            let ancestors = doc.ancestors(*u);
            backgrounds
                .iter()
                .any(|g| g.id == *u || ancestors.contains(&g.id))
        });
        Some((clip, all))
    }

    /// The cloth the selected objects lie on, and for each of them what is
    /// a background or a sticker on it: the object itself, or the clip
    /// frame on the cloth holding it (an object inside a clip frame bends
    /// with that frame as one). None when they do not all lie on one
    /// cloth, or there are too many of them to ask each frame.
    fn selection_cloth_units(&self) -> Option<(ShapeId, Vec<ShapeId>)> {
        if self.selection.is_empty() || self.selection.len() > 64 {
            return None;
        }
        let doc = self.doc();
        let mut clip = None;
        let mut units = Vec::new();
        for id in self.selection.iter() {
            if doc.shape(*id).is_ok() {
                return None;
            }
            let ancestors = doc.ancestors(*id);
            let k = ancestors
                .iter()
                .rposition(|a| doc.find_shape(*a).is_some_and(|s| cloth_of(s).is_some()))?;
            let c = ancestors[k];
            if clip.is_some_and(|x| x != c) {
                return None;
            }
            clip = Some(c);
            // Below the cloth, groups are opened; the first clip frame (or
            // other object) is what lies on the cloth as one.
            let unit = ancestors[k + 1..]
                .iter()
                .copied()
                .find(|a| {
                    doc.find_shape(*a)
                        .is_some_and(|s| !matches!(s.kind, ShapeKind::Group { .. }))
                })
                .unwrap_or(*id);
            if !units.contains(&unit) {
                units.push(unit);
            }
        }
        clip.map(|c| (c, units))
    }

    /// The selected objects on a cloth made its background (`on`): spread
    /// together corner to corner over the cloth and printed on the net of
    /// its faces; or stickers again: each background the selection is (or
    /// lies in) back to the size and place it had, folding from the face
    /// it lies on. One undo step.
    pub fn set_selection_cloth_background(&mut self, on: bool) {
        if let Some((clip, units)) = self.selection_cloth_units() {
            self.set_cloth_background(clip, &units, on);
        }
    }

    /// Whether the contents of clip frame `clip` are all its cloth's
    /// background (Some(true)), all stickers (Some(false)) or some of each
    /// (None); None too without a cloth or contents.
    pub fn clip_cloth_role(&self, clip: ShapeId) -> Option<bool> {
        let s = self.doc().find_shape(clip)?;
        let ShapeKind::ClipFrame { contents, .. } = &s.kind else {
            return None;
        };
        let backgrounds = cloth_backgrounds(s);
        let n = contents
            .iter()
            .filter(|c| backgrounds.iter().any(|g| g.id == c.id))
            .count();
        match n {
            _ if contents.is_empty() || cloth_of(s).is_none() => None,
            0 => Some(false),
            n if n == contents.len() => Some(true),
            _ => None,
        }
    }

    /// Everything in clip frame `clip` made its cloth's background (`on`)
    /// or stickers, as [`Self::set_selection_cloth_background`] does.
    pub fn set_clip_cloth_background(&mut self, clip: ShapeId, on: bool) {
        let ids: Vec<ShapeId> = match self.doc().find_shape(clip).map(|s| &s.kind) {
            Some(ShapeKind::ClipFrame { contents, .. }) => contents.iter().map(|c| c.id).collect(),
            _ => return,
        };
        self.set_cloth_background(clip, &ids, on);
    }

    /// Objects `ids` on the cloth of clip frame `clip` made its background
    /// (`on`) or stickers, one undo step.
    fn set_cloth_background(&mut self, clip: ShapeId, ids: &[ShapeId], on: bool) {
        let Some(s) = self.doc().find_shape(clip).cloned() else {
            return;
        };
        let Some(c) = cloth_shape(&s) else {
            return;
        };
        // On the page: the clip frame may lie in a group.
        let Some(m) = self.doc().shape_on_page(clip).map(|p| p.transform) else {
            return;
        };
        if m.determinant().abs() < 1e-12 {
            return;
        }
        let doc = self.doc();
        let mut backgrounds = cloth_backgrounds(&s);
        // Only what still lies on this cloth stays listed.
        backgrounds.retain(|g| doc.ancestors(g.id).contains(&clip));
        let within = |id: ShapeId, g: &cloth::ClothBackground| {
            g.id == id || doc.ancestors(id).contains(&g.id)
        };
        // A background inside one of `ids` (an object of a group picked).
        let inside =
            |g: &cloth::ClothBackground| ids.iter().any(|id| doc.ancestors(g.id).contains(id));
        let mut cmds = Vec::new();
        if on {
            let ids: Vec<ShapeId> = ids
                .iter()
                .copied()
                .filter(|id| !backgrounds.iter().any(|g| within(*id, g)))
                .collect();
            // Their box in the clip frame's own space.
            let placed = ids
                .iter()
                .filter_map(|id| {
                    let mut p = doc.shape_on_page(*id)?;
                    p.transform = m.inverse() * p.transform;
                    Some(p.bounds())
                })
                .reduce(|a, b| a.union(b));
            let Some(placed) = placed else {
                return;
            };
            let local = cloth::box_to_box(
                placed,
                cloth::fit_target(&c, placed, cloth::ClothFit::Stretch),
            );
            cmds.push(Command::TransformShapes {
                shapes: ids.clone(),
                transform: m * local * m.inverse(),
            });
            // A background inside them is spread with them now, as one.
            backgrounds.retain(|g| !inside(g));
            backgrounds.extend(ids.into_iter().map(|id| cloth::ClothBackground {
                id,
                stretch: local.as_coeffs(),
            }));
        } else {
            let back: Vec<cloth::ClothBackground> = backgrounds
                .iter()
                .filter(|g| ids.iter().any(|id| within(*id, g)) || inside(g))
                .copied()
                .collect();
            for g in &back {
                let local = Affine::new(g.stretch);
                if local.determinant().abs() > 1e-12 {
                    cmds.push(Command::TransformShapes {
                        shapes: vec![g.id],
                        transform: m * local.inverse() * m.inverse(),
                    });
                }
            }
            backgrounds.retain(|g| !back.contains(g));
        }
        cmds.insert(
            0,
            Command::SetEffects {
                shape: clip,
                effects: with_backgrounds(&s.effects, &backgrounds),
            },
        );
        let label = if on {
            "Cloth Background"
        } else {
            "Cloth Sticker"
        };
        if let Err(e) = self.engine.run_batch(label, &cmds) {
            self.status = e.to_string();
        }
    }

    /// How many creases the clip frame's cloth has.
    pub fn clip_cloth_creases(&self, clip: ShapeId) -> usize {
        self.doc()
            .find_shape(clip)
            .map(|s| cloth_creases(s).len())
            .unwrap_or(0)
    }

    /// The creases `ks` taken off the clip frame's cloth, in one step
    /// (none: nothing done).
    pub fn remove_clip_cloth_creases(&mut self, clip: ShapeId, ks: &[usize]) {
        if ks.is_empty() {
            return;
        }
        self.set_clip_effects(clip, "Remove Cloth Crease", |effects| {
            for e in effects.iter_mut() {
                if let Effect::Cloth { creases, .. } = e {
                    let mut k = 0;
                    creases.retain(|_| {
                        k += 1;
                        !ks.contains(&(k - 1))
                    });
                }
            }
        });
    }

    /// Remove Creases: every crease taken off the clip frame's cloth.
    pub fn clear_clip_cloth_creases(&mut self, clip: ShapeId) {
        self.set_clip_effects(clip, "Remove Cloth Creases", |effects| {
            for e in effects.iter_mut() {
                if let Effect::Cloth { creases, .. } = e {
                    creases.clear();
                }
            }
        });
    }

    /// While Draw Wrinkle is on: a drag draws a wrinkle along the pointer's
    /// path on the clip frame's cloth. A right-click, a click off the
    /// clip frame (which then does what it does with the tool), or the
    /// clip frame no longer the selection turns it off; so do Esc and
    /// another tool. Returns true when it took the input.
    pub fn cloth_wrinkle_input(&mut self, response: &egui::Response, p: Point) -> bool {
        let Some(clip) = self.cloth_wrinkle_drawing else {
            return false;
        };
        let Some(s) = self.doc().find_shape(clip).cloned() else {
            self.stop_cloth_wrinkle_drawing();
            return false;
        };
        if !self.settings.cloth_tools || self.selection != [clip] || cloth_shape(&s).is_none() {
            self.stop_cloth_wrinkle_drawing();
            return false;
        }
        if response.secondary_clicked() {
            // With the pen, a right-click finishes the crease being drawn;
            // with none being drawn, it stops.
            if self.cloth_pen.is_empty() {
                self.stop_cloth_wrinkle_drawing();
            } else {
                self.finish_cloth_pen();
            }
            return true;
        }
        // With Alt a click takes away the wrinkle under the pointer, and a
        // drag every wrinkle it passes over (when it lets go, one step).
        let primary = egui::PointerButton::Primary;
        let alt = response.ctx.input(|i| i.modifiers.alt);
        let reach = 8.0 / self.view.zoom.max(1e-6) as f64;
        if alt && response.clicked() {
            if self.cloth_drawing_creases {
                if let Some(k) = crease_near(&s, &[p], reach) {
                    self.remove_clip_cloth_creases(clip, &[k]);
                }
            } else if let Some(k) = wrinkle_near(&s, &[p], reach) {
                self.remove_clip_cloth_wrinkles(clip, &[k]);
            }
            return true;
        }
        if alt && response.drag_started_by(primary) {
            let from = response
                .ctx
                .input(|i| i.pointer.press_origin())
                .map(|o| self.view.to_page(o))
                .unwrap_or(p);
            self.cloth_wrinkle_erase = Some(Vec::new());
            self.cloth_wrinkle_stroke = vec![from];
        }
        if let Some(mut hit) = self.cloth_wrinkle_erase.take() {
            // The way from the last point, so a fast drag misses none.
            let last = self.cloth_wrinkle_stroke.last().copied().unwrap_or(p);
            let n = (((p - last).hypot() / (reach * 0.5)).ceil() as usize).clamp(1, 200);
            let way: Vec<Point> = (0..=n).map(|i| last.lerp(p, i as f64 / n as f64)).collect();
            let near = if self.cloth_drawing_creases {
                creases_near(&s, &way, reach)
            } else {
                wrinkles_near(&s, &way, reach)
            };
            for k in near {
                if !hit.contains(&k) {
                    hit.push(k);
                }
            }
            self.cloth_wrinkle_stroke = vec![p];
            if response.drag_stopped_by(primary)
                || !response.ctx.input(|i| i.pointer.primary_down())
            {
                self.cloth_wrinkle_stroke.clear();
                if self.cloth_drawing_creases {
                    self.remove_clip_cloth_creases(clip, &hit);
                } else {
                    self.remove_clip_cloth_wrinkles(clip, &hit);
                }
            } else {
                self.cloth_wrinkle_erase = Some(hit);
            }
            return true;
        }
        if self.cloth_drawing_creases {
            return self.cloth_pen_input(response, p, clip, &s);
        }
        if response.clicked() && !on_clip_frame(&s, p) {
            self.stop_cloth_wrinkle_drawing();
            return false;
        }
        // One point every few pixels along the way.
        let step = 6.0 / self.view.zoom.max(1e-6) as f64;
        if response.drag_started_by(primary) {
            let from = response
                .ctx
                .input(|i| i.pointer.press_origin())
                .map(|o| self.view.to_page(o))
                .unwrap_or(p);
            self.cloth_wrinkle_stroke = vec![from];
        }
        if response.dragged_by(primary) {
            let far = self
                .cloth_wrinkle_stroke
                .last()
                .is_none_or(|q| (*q - p).hypot() >= step);
            if far {
                self.cloth_wrinkle_stroke.push(p);
            }
        }
        if response.drag_stopped_by(primary) {
            let mut stroke = std::mem::take(&mut self.cloth_wrinkle_stroke);
            if stroke.last().is_some_and(|q| (*q - p).hypot() > 1e-9) {
                stroke.push(p);
            }
            self.add_clip_cloth_wrinkle(clip, &stroke);
        }
        true
    }

    /// Draw Crease's pen. A click puts a point, straight from the one
    /// before; a press dragged puts a point and bends the stretch to it
    /// (and the next one) along the drag, as a pen does. A double-click,
    /// Enter or a right-click finishes the crease; Esc drops it; Backspace
    /// takes the last point back. With no crease being drawn, a drag that
    /// starts on a point of a crease moves it, one that starts on a
    /// stretch bends it through the pointer, and a double-click on a bent
    /// stretch makes it straight again. A drag that starts on a corner of a
    /// face (one not on a point of a crease) moves it along the face's
    /// outline; a double-click on it gives the face back the corners it
    /// chooses on its own. A click off the clip frame (and
    /// off its creases), with no crease being drawn, turns Draw Crease off.
    fn cloth_pen_input(
        &mut self,
        response: &egui::Response,
        p: Point,
        clip: ShapeId,
        s: &Shape,
    ) -> bool {
        let primary = egui::PointerButton::Primary;
        let px = 1.0 / self.view.zoom.max(1e-6) as f64;
        let reach = 8.0 * px;
        let press = response
            .ctx
            .input(|i| i.pointer.press_origin())
            .map(|o| self.view.to_page(o))
            .unwrap_or(p);
        if response.double_clicked() {
            // The first click of the two put a point: with no crease drawn
            // before it, the double-click is on a crease, not the pen's.
            if self.cloth_pen.len() <= 1 {
                self.cancel_cloth_pen();
                match crease_part_at(s, p, reach) {
                    Some((_, CreasePart::Point(_))) => {}
                    hit => {
                        if let Some((face, _)) = face_corner_at(s, p, reach) {
                            self.reset_clip_cloth_face_corners(clip, face);
                        } else if let Some((k, CreasePart::Stretch(i))) = hit {
                            self.straighten_clip_cloth_crease(clip, k, i);
                        }
                    }
                }
            } else {
                self.finish_cloth_pen();
            }
            return true;
        }
        if response.clicked() {
            // A click on a face's label, with no crease being drawn, opens
            // the menu naming the face.
            if self.cloth_pen.is_empty() {
                if let Some(l) = face_label_at(s, p, self.view.zoom as f64) {
                    let at =
                        response.interact_pointer_pos().unwrap_or_default() + egui::vec2(8.0, 8.0);
                    self.cloth_face_menu = Some(FaceMenu {
                        clip,
                        face: l.face,
                        at,
                        fresh: true,
                    });
                    return true;
                }
            }
            if self.cloth_pen.is_empty() {
                let near_frame = s.bounds().inflate(20.0 * px, 20.0 * px).contains(p);
                if !near_frame && crease_part_at(s, p, reach).is_none() {
                    self.stop_cloth_wrinkle_drawing();
                    return false;
                }
            }
            self.cloth_pen_add(p, 2.0 * px);
            return true;
        }
        if response.drag_started_by(primary) {
            if self.cloth_pen.is_empty() {
                let hit = crease_part_at(s, press, reach);
                if !matches!(hit, Some((_, CreasePart::Point(_)))) {
                    if let Some((face, corner)) = face_corner_at(s, press, reach) {
                        self.cloth_corner_grab = Some(FaceCornerGrab {
                            clip,
                            face,
                            corner,
                            to: p,
                        });
                        return true;
                    }
                }
                if let Some((crease, part)) = hit {
                    self.cloth_crease_grab = Some(CreaseGrab {
                        clip,
                        crease,
                        part,
                        to: p,
                    });
                    return true;
                }
            }
            self.cloth_pen_add(press, 2.0 * px);
        }
        if response.dragged_by(primary) {
            if let Some(g) = self.cloth_corner_grab.as_mut() {
                g.to = p;
            } else if let Some(g) = self.cloth_crease_grab.as_mut() {
                g.to = p;
            } else if let Some(&node) = self.cloth_pen.last() {
                // The drag is the way the crease leaves the point: the
                // stretch coming in bends to meet it, the next one goes on.
                let d = p - node;
                if d.hypot() > 3.0 * px {
                    self.cloth_pen_out = Some(d);
                    if let Some(b) = self.cloth_pen_bends.last_mut() {
                        *b = Some(node - d);
                    }
                }
            }
        }
        if response.drag_stopped_by(primary) {
            if let Some(g) = self.cloth_crease_grab.take() {
                self.move_clip_cloth_crease(g);
            }
            if let Some(g) = self.cloth_corner_grab.take() {
                self.move_clip_cloth_face_corner(g);
            }
        }
        true
    }

    /// Smooth Out: every pulled grid point back where the frame's outline
    /// puts it.
    pub fn smooth_out_clip_cloth(&mut self, clip: ShapeId) {
        self.set_clip_effects(clip, "Smooth Out Cloth", |effects| {
            for e in effects.iter_mut() {
                if let Effect::Cloth { moves, .. } = e {
                    moves.clear();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracedraw_core::geometry::Rect;
    use tracedraw_core::{Color, Fill, ShapeKind};

    /// The cloth's controls are on in these tests, off in a new copy of
    /// the program.
    fn clip_frame(app: &mut App) -> ShapeId {
        app.settings.cloth_tools = true;
        let layer = app.active_layer().expect("layer");
        let add = |app: &mut App, r: Rect| {
            let id = app.engine.new_shape_id();
            let mut s = Shape::new(
                id,
                ShapeKind::Rect {
                    rect: r,
                    radius: 0.0,
                    corners: None,
                },
            );
            s.fill = Fill::Solid(Color::rgb8(200, 0, 0));
            app.run(Command::AddShape { layer, shape: s });
            id
        };
        let frame = add(app, Rect::new(0.0, 0.0, 60.0, 40.0));
        let inside = add(app, Rect::new(5.0, 5.0, 50.0, 30.0));
        app.place_inside(vec![inside], frame);
        app.doc()
            .all_layers()
            .flat_map(|l| &l.shapes)
            .find(|s| matches!(s.kind, ShapeKind::ClipFrame { .. }))
            .map(|s| s.id)
            .expect("a clip frame")
    }

    /// Frame Type > Create Cloth makes the object an empty clip frame on a
    /// cloth, one undo step; creases and wrinkles can be put on it while it
    /// holds nothing, and the first contents put in lie on it corner to
    /// corner, the creases kept.
    #[test]
    fn a_cloth_shaped_empty_takes_its_contents_as_shaped() {
        let mut app = App::headless();
        let layer = app.active_layer().expect("layer");
        let add = |app: &mut App, r: Rect| {
            let id = app.engine.new_shape_id();
            let mut s = Shape::new(
                id,
                ShapeKind::Rect {
                    rect: r,
                    radius: 0.0,
                    corners: None,
                },
            );
            s.fill = Fill::Solid(Color::rgb8(200, 0, 0));
            app.run(Command::AddShape { layer, shape: s });
            id
        };
        let frame = add(&mut app, Rect::new(0.0, 0.0, 60.0, 40.0));
        app.select(vec![frame]);
        app.objects_to_cloths();
        let s = app.doc().find_shape(frame).cloned().expect("clip");
        assert!(matches!(&s.kind, ShapeKind::ClipFrame { contents, .. } if contents.is_empty()));
        assert_eq!(
            app.clip_cloth(frame),
            Some((cloth::DEFAULT_CELLS, cloth::DEFAULT_CELLS, false, false))
        );
        assert!(cloth_shape(&s).is_some());
        // Shaped while empty.
        app.add_clip_cloth_pen_crease(
            frame,
            &[Point::new(30.0, -1.0), Point::new(30.0, 41.0)],
            &[],
        );
        app.add_clip_cloth_wrinkle(frame, &[Point::new(45.0, 5.0), Point::new(45.0, 35.0)]);
        assert_eq!(app.clip_cloth_creases(frame), 1);
        // Small contents put in are laid over the whole cloth.
        let inside = add(&mut app, Rect::new(20.0, 15.0, 30.0, 25.0));
        app.place_inside(vec![inside], frame);
        let s = app.doc().find_shape(frame).cloned().expect("clip");
        let ShapeKind::ClipFrame { contents, .. } = &s.kind else {
            panic!("not a clip frame");
        };
        assert_eq!(contents.len(), 1);
        let r = contents[0].bounds();
        assert!(
            (r.x0 - 0.0).abs() < 0.05 && (r.x1 - 60.0).abs() < 0.05,
            "{r:?}"
        );
        assert!(
            (r.y0 - 0.0).abs() < 0.05 && (r.y1 - 40.0).abs() < 0.05,
            "{r:?}"
        );
        assert_eq!(app.clip_cloth_creases(frame), 1);
        assert_eq!(cloth_wrinkles(&s).len(), 1);
        // Putting in and fitting are one step: undone, the cloth is empty
        // again, shaped as it was.
        let _ = app.engine.undo();
        let s = app.doc().find_shape(frame).cloned().expect("clip");
        assert!(matches!(&s.kind, ShapeKind::ClipFrame { contents, .. } if contents.is_empty()));
        assert_eq!(app.clip_cloth_creases(frame), 1);
        // Back to the rectangle it was: undo past the contents' drawing,
        // the wrinkle, the crease and Create Cloth.
        for _ in 0..4 {
            let _ = app.engine.undo();
        }
        let s = app.doc().find_shape(frame).cloned().expect("rect");
        assert!(matches!(s.kind, ShapeKind::Rect { .. }));
    }
    /// What is put on a cloth that already holds something is a sticker:
    /// a small logo stays where it was put, at its size, while what was
    /// put on the empty cloth first is its background, spread over it.
    #[test]
    fn what_is_added_later_is_a_sticker_where_it_is_put() {
        let mut app = App::headless();
        let layer = app.active_layer().expect("layer");
        let add = |app: &mut App, r: Rect| {
            let id = app.engine.new_shape_id();
            let mut s = Shape::new(
                id,
                ShapeKind::Rect {
                    rect: r,
                    radius: 0.0,
                    corners: None,
                },
            );
            s.fill = Fill::Solid(Color::rgb8(200, 0, 0));
            app.run(Command::AddShape { layer, shape: s });
            id
        };
        let frame = add(&mut app, Rect::new(0.0, 0.0, 60.0, 40.0));
        app.select(vec![frame]);
        app.objects_to_cloths();
        let back = add(&mut app, Rect::new(10.0, 10.0, 20.0, 20.0));
        app.place_inside(vec![back], frame);
        let logo = add(&mut app, Rect::new(20.0, 15.0, 30.0, 25.0));
        app.place_inside(vec![logo], frame);
        let s = app.doc().find_shape(frame).cloned().expect("clip");
        let ShapeKind::ClipFrame { contents, .. } = &s.kind else {
            panic!("not a clip frame");
        };
        let r = contents[0].bounds();
        assert!(
            (r.x0 - 0.0).abs() < 0.05 && (r.x1 - 60.0).abs() < 0.05,
            "{r:?}"
        );
        assert_eq!(
            cloth_backgrounds(&s)
                .iter()
                .map(|g| g.id)
                .collect::<Vec<_>>(),
            vec![back]
        );
        let r = contents[1].bounds();
        assert!(
            (r.x0 - 20.0).abs() < 0.05 && (r.x1 - 30.0).abs() < 0.05,
            "{r:?}"
        );
        assert!(
            (r.y0 - 15.0).abs() < 0.05 && (r.y1 - 25.0).abs() < 0.05,
            "{r:?}"
        );
        // Laid on the cloth, it stays in the middle of the frame, small.
        let shown = tracedraw_core::live::evaluate(&s).main;
        let ShapeKind::ClipFrame { contents, .. } = &shown.kind else {
            panic!("not a clip frame");
        };
        let r = contents[1].bounds();
        assert!(r.width() < 20.0 && r.height() < 20.0, "{r:?}");
        assert!(r.x0 > 10.0 && r.x1 < 50.0, "{r:?}");
    }

    /// A Ctrl+click on a cloth does not take its contents out flat for
    /// editing: it picks the object under the pointer where it is drawn
    /// on the cloth, bent, one level further in at each click as in a
    /// group (a group inside the cloth, then the object in the group).
    #[test]
    fn a_ctrl_click_on_a_cloth_picks_what_is_drawn_there() {
        let mut app = App::headless();
        let layer = app.active_layer().expect("layer");
        let add = |app: &mut App, kind: ShapeKind| {
            let id = app.engine.new_shape_id();
            let mut s = Shape::new(id, kind);
            s.fill = Fill::Solid(Color::rgb8(200, 0, 0));
            app.run(Command::AddShape { layer, shape: s });
            id
        };
        let rect = |r: Rect| ShapeKind::Rect {
            rect: r,
            radius: 0.0,
            corners: None,
        };
        // A trapezoid narrow at the top: the frame's box, laid on it,
        // narrows there too.
        let mut path = tracedraw_core::geometry::BezPath::new();
        path.move_to(Point::new(0.0, 0.0));
        path.line_to(Point::new(100.0, 0.0));
        path.line_to(Point::new(60.0, 100.0));
        path.line_to(Point::new(40.0, 100.0));
        path.close_path();
        let frame = add(&mut app, ShapeKind::Path { path, closed: true });
        app.select(vec![frame]);
        app.objects_to_cloths();
        // A strip down the left of the box, in a group with a second one.
        let strip = add(&mut app, rect(Rect::new(0.0, 0.0, 20.0, 100.0)));
        let other = add(&mut app, rect(Rect::new(80.0, 0.0, 100.0, 100.0)));
        app.select(vec![strip, other]);
        app.group_selection();
        let group = app.selection[0];
        app.place_inside(vec![group], frame);
        app.select(Vec::new());
        // Near the top the strip is drawn at x 38 to 43, where it does not
        // lie flat (x 0 to 20).
        let at = Point::new(40.0, 95.0);
        assert!(!app.ctrl_click_edits_clip_frame(at));
        assert!(app.clip_frame_edit.is_none());
        assert_eq!(app.hit_test_step(at), Some(group));
        app.select(vec![group]);
        assert_eq!(app.hit_test_step(at), Some(strip));
        // Where the strip lies flat, but is not drawn, nothing of it.
        app.select(vec![group]);
        assert_ne!(app.hit_test_step(Point::new(10.0, 95.0)), Some(strip));
    }

    /// An object on a cloth dragged: the drawing holds it moved as far as
    /// the pointer has gone at each step (not further, each step's move
    /// taken back first), so the cloth bends it where it is now, and the
    /// cloth's part is drawn quickly; let go, it is one undo step.
    #[test]
    fn an_object_on_a_cloth_bends_as_it_is_dragged() {
        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        app.toggle_clip_cloth(clip);
        let inside = match &app.doc().find_shape(clip).expect("clip").kind {
            ShapeKind::ClipFrame { contents, .. } => contents[0].id,
            _ => panic!("not a clip frame"),
        };
        let at = |app: &App| app.doc().shape_on_page(inside).expect("inside").bounds();
        let was = at(&app);
        let drawn = |app: &App| {
            let shown =
                tracedraw_core::live::evaluate(app.doc().find_shape(clip).expect("clip")).main;
            let ShapeKind::ClipFrame { contents, .. } = &shown.kind else {
                panic!("not a clip frame");
            };
            contents[0].bounds()
        };
        let flat = drawn(&app);
        app.select(vec![inside]);
        assert_eq!(app.cloth_under_selection(), Some(clip));
        // Over its own cloth all the time: that is no place to drop it.
        assert_eq!(app.frame_under_pointer(was.center()), None);
        let start = Point::new(20.0, 20.0);
        let drag_to = |app: &mut App, dx: f64| {
            app.drag = crate::app::Drag::Move {
                start,
                last: start + Vec2::new(dx, 0.0),
                total: Vec2::new(dx, 0.0),
                start_bounds: was,
                source: None,
                start_geometry: None,
            };
            app.cloth_live_move_step();
        };
        drag_to(&mut app, 5.0);
        assert!((at(&app).x0 - was.x0 - 5.0).abs() < 1e-9, "{:?}", at(&app));
        assert_eq!(app.effect_drag_shape(), Some(clip));
        drag_to(&mut app, 8.0);
        assert!(
            (at(&app).x0 - was.x0 - 8.0).abs() < 1e-9,
            "not 13: {:?}",
            at(&app)
        );
        // Laid on the cloth where it is now: its warped copy moved too.
        let now = drawn(&app);
        assert!((now.x0 - flat.x0 - 8.0).abs() < 1.0, "{flat:?} {now:?}");
        // Let go: the shown move is taken back and the move made, one step.
        app.cloth_live_move_drop();
        assert!((at(&app).x0 - was.x0).abs() < 1e-9);
        // The cloth's quick picture stays until the page's picture comes:
        // the page's picture of before showed the object back for a beat.
        assert_eq!(app.effect_preview_hold.get().map(|h| h.0), Some(clip));
        app.finish_transform(Affine::translate(Vec2::new(8.0, 0.0)));
        app.drag = crate::app::Drag::None;
        assert!((at(&app).x0 - was.x0 - 8.0).abs() < 1e-9);
        assert_eq!(app.effect_drag_shape(), None);
        let _ = app.engine.undo();
        assert!((at(&app).x0 - was.x0).abs() < 1e-9, "one undo puts it back");
        // An object on a layer is not moved so.
        let layer = app.active_layer().expect("layer");
        let id = app.engine.new_shape_id();
        app.run(Command::AddShape {
            layer,
            shape: Shape::new(
                id,
                ShapeKind::Rect {
                    rect: Rect::new(0.0, 0.0, 5.0, 5.0),
                    radius: 0.0,
                    corners: None,
                },
            ),
        });
        app.select(vec![id]);
        assert_eq!(app.cloth_under_selection(), None);
        drag_to(&mut app, 5.0);
        assert!(app.cloth_move_live.is_none());
    }

    /// Extract Contents on a cloth: the contents come out and the frame
    /// stays a cloth, empty, its corners and creases kept, ready for new
    /// contents; one undo step gives it all back. Contents dropped with K
    /// in place of the old ones keep the cloth too.
    #[test]
    fn extracting_the_contents_keeps_the_cloth() {
        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        app.toggle_clip_cloth(clip);
        app.add_clip_cloth_pen_crease(clip, &[Point::new(30.0, -1.0), Point::new(30.0, 41.0)], &[]);
        let effects = app.doc().find_shape(clip).expect("clip").effects.clone();
        app.select(vec![clip]);
        app.extract_clip_contents();
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        assert!(matches!(&s.kind, ShapeKind::ClipFrame { contents, .. } if contents.is_empty()));
        assert_eq!(s.effects, effects);
        assert_eq!(app.clip_cloth_creases(clip), 1);
        let _ = app.engine.undo();
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        assert!(matches!(&s.kind, ShapeKind::ClipFrame { contents, .. } if contents.len() == 1));
        assert_eq!(s.effects, effects);
        // Replaced with K held: the new contents lie on the same cloth.
        let layer = app.active_layer().expect("layer");
        let id = app.engine.new_shape_id();
        app.run(Command::AddShape {
            layer,
            shape: Shape::new(
                id,
                ShapeKind::Rect {
                    rect: Rect::new(0.0, 0.0, 10.0, 10.0),
                    radius: 0.0,
                    corners: None,
                },
            ),
        });
        app.replace_clip_contents(vec![id], clip);
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        assert!(
            matches!(&s.kind, ShapeKind::ClipFrame { contents, .. } if contents.len() == 1 && contents[0].id == id)
        );
        assert_eq!(s.effects, effects);
    }

    /// A selected clip frame on a cloth shows its grid in the colour the
    /// settings give, with any tool; turned off in View, none shows.
    #[test]
    fn the_cloth_grid_shows_in_its_colour_and_can_be_hidden() {
        let ctx = egui::Context::default();
        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        app.toggle_clip_cloth(clip);
        app.select(vec![clip]);
        app.tool = crate::tools::Tool::Pick;
        app.settings.cloth_grid_color = tracedraw_core::Color::rgb8(255, 140, 0);
        let lines = |app: &App| -> Vec<egui::Color32> {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                crate::canvas::draw_cloth_grids(app, ui.painter());
            });
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Path(p) => Some(p.stroke.color.clone()),
                    _ => None,
                })
                .filter_map(|c| match c {
                    egui::epaint::ColorMode::Solid(c) => Some(c),
                    _ => None,
                })
                .collect()
        };
        let shown = lines(&app);
        // 13 rows and 13 columns of a 12 x 12 grid, the edge's 4 twice
        // (its light halo under it), and with the Pick tool the set square
        // at each corner, on its halo too.
        assert_eq!(shown.len(), 13 + 13 + 4 + 4 * 2, "{shown:?}");
        assert!(shown.contains(&egui::Color32::from_rgb(255, 140, 0)));
        app.settings.cloth_grid = false;
        assert!(lines(&app).is_empty());
    }

    /// The cloth is off in a new copy of the program: neither its grid, its
    /// points and handles nor the drawing of creases answer, with the
    /// Pick or the Shape tool, while a drawing that holds a cloth shows it
    /// bent all the same.
    #[test]
    fn with_its_option_off_a_cloth_shows_bent_and_has_no_controls() {
        assert!(!crate::settings::Settings::default().cloth_tools);
        assert!(!App::headless().settings.cloth_tools);
        let ctx = egui::Context::default();
        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        app.toggle_clip_cloth(clip);
        // A corner slid along the outline, so the contents bend.
        let mut s = app.doc().find_shape(clip).cloned().expect("clip");
        if let Some(effects) = move_cloth_corner(&s, 0, Vec2::new(15.0, 0.0)) {
            app.run(Command::SetEffects {
                shape: clip,
                effects,
            });
        }
        s = app.doc().find_shape(clip).cloned().expect("clip");
        app.select(vec![clip]);
        app.snap.off = true;
        let handle = app.cloth_corner_handles(&s)[0].1;
        let node = cloth_nodes(&s)[60].1;
        let drawn = |app: &App| {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                crate::canvas::draw_cloth_grids(app, ui.painter());
                crate::canvas::draw_effect_nodes(app, ui.painter());
            });
            out.textures_delta.clear();
            out.shapes
                .iter()
                .filter(|s| !matches!(s.shape, egui::Shape::Noop))
                .count()
        };
        let picture = |app: &App| {
            let area = Rect::new(0.0, 0.0, 60.0, 40.0);
            crate::effect_drag_preview::render_area(app.doc(), app.page, area, 2.0)
                .expect("a picture")
                .0
        };
        let bent = picture(&app);
        app.tool = crate::tools::Tool::Shape;
        assert!(drawn(&app) > 0);
        assert!(app.effect_node_at(node).is_some());
        assert!(app.effect_node_at(handle).is_some());

        app.settings.cloth_tools = false;
        for tool in [crate::tools::Tool::Pick, crate::tools::Tool::Shape] {
            app.tool = tool;
            assert_eq!(drawn(&app), 0, "{tool:?}");
            assert!(app.effect_node_at(node).is_none(), "{tool:?}");
            assert!(app.effect_node_at(handle).is_none(), "{tool:?}");
        }
        assert!(app.cloth_corner_handles(&s).is_empty());
        assert!(bent == picture(&app), "the cloth is drawn as before");
        // And it is bent: without the effect the picture is another.
        app.run(Command::SetEffects {
            shape: clip,
            effects: Vec::new(),
        });
        assert!(bent != picture(&app));
    }

    /// Turned on, the cloth takes the contents corner to corner, one undo
    /// step with it; Fit Contents Proportionally then keeps their
    /// proportions on the cloth, and scaling them after leaves them so.
    #[test]
    fn the_cloth_fits_its_contents_and_keeps_them_in_proportion() {
        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        let inner_box = |app: &App| -> Rect {
            let Some(ShapeKind::ClipFrame { contents, .. }) =
                app.doc().find_shape(clip).map(|s| s.kind.clone())
            else {
                panic!("clip frame");
            };
            contents
                .iter()
                .map(|c| c.bounds())
                .reduce(|a, b| a.union(b))
                .expect("contents")
        };
        let near = |a: Rect, b: Rect| {
            [(a.x0, b.x0), (a.y0, b.y0), (a.x1, b.x1), (a.y1, b.y1)]
                .iter()
                .all(|(p, q)| (p - q).abs() < 1e-6)
        };
        app.toggle_clip_cloth(clip);
        assert!(
            near(inner_box(&app), Rect::new(0.0, 0.0, 60.0, 40.0)),
            "{:?}",
            inner_box(&app)
        );
        let _ = app.engine.undo();
        assert!(app.clip_cloth(clip).is_none());
        assert!(
            near(inner_box(&app), Rect::new(5.0, 5.0, 50.0, 30.0)),
            "{:?}",
            inner_box(&app)
        );
        let _ = app.engine.redo();
        // A 45 x 25 rectangle made to fit whole, in proportion.
        app.run(Command::TransformShapes {
            shapes: vec![app_contents(&app, clip)],
            transform: Affine::scale_non_uniform(45.0 / 60.0, 25.0 / 40.0),
        });
        app.fit_clip_contents(clip, crate::ui::clip_bar::FitContents::FitProportionally);
        let b = inner_box(&app);
        assert!((b.width() - 60.0).abs() < 1e-6, "{b:?}");
        assert!((b.height() - 60.0 * 25.0 / 45.0).abs() < 1e-6, "{b:?}");
        assert!(
            (b.center() - Point::new(30.0, 20.0)).hypot() < 1e-6,
            "{b:?}"
        );
    }

    fn app_contents(app: &App, clip: ShapeId) -> ShapeId {
        match app.doc().find_shape(clip).map(|s| &s.kind) {
            Some(ShapeKind::ClipFrame { contents, .. }) => contents[0].id,
            _ => panic!("clip frame"),
        }
    }
    /// A cloth's corner handles lie outside its corners, clear of the
    /// frame's nodes and of the selection box's handles, and answer both
    /// the Pick and the Shape tool; the inner points stay the Shape tool's.
    #[test]
    fn corner_handles_lie_outside_for_both_tools() {
        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        app.toggle_clip_cloth(clip);
        app.select(vec![clip]);
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        let pick = app.settings.nodes.pick_px();
        let reach = f64::from(app.handle_reach());
        let handles = app.cloth_corner_handles(&s);
        assert_eq!(handles.len(), 4);
        let boxes: Vec<egui::Pos2> = app
            .handle_positions(app.selection_bounds().expect("selection"))
            .iter()
            .map(|(_, p)| *p)
            .collect();
        for (_, h, corner) in &handles {
            let at = app.view.to_screen(*h);
            assert!(f64::from(at.distance(app.view.to_screen(*corner))) > 2.0 * pick);
            for q in &boxes {
                assert!(f64::from(at.distance(*q)) >= reach + pick, "{at:?} {q:?}");
            }
        }
        let (_, handle, corner) = handles[0];
        // Corner 0 of the 60 x 40 frame is its bottom left: the handle lies
        // out beyond it, down and to the left.
        let local = s.transform.inverse() * handle;
        assert!(local.x < 0.0 && local.y < 0.0, "{local:?}");
        for tool in [crate::tools::Tool::Pick, crate::tools::Tool::Shape] {
            app.tool = tool;
            assert_eq!(
                app.effect_node_at(handle),
                Some((clip, CLOTH_CORNER_BASE)),
                "{tool:?}"
            );
            // On the corner itself no handle: the frame's node is free.
            assert!(app
                .effect_node_at(corner)
                .is_none_or(|(_, k)| cloth_corner_of(k).is_none()));
        }
        let mid = s.transform * cloth_shape(&s).expect("cloth").grid()[6 * 13 + 6];
        app.tool = crate::tools::Tool::Shape;
        assert_eq!(
            app.effect_node_at(mid),
            Some((clip, CLOTH_NODE_BASE + 6 * 13 + 6))
        );
        app.tool = crate::tools::Tool::Pick;
        assert!(app.effect_node_at(mid).is_none());
    }

    /// Dragging a corner handle, with either tool, slides its corner along
    /// the outline; one undo step takes the whole drag back.
    #[test]
    fn a_corner_handle_drags_its_corner_along_the_outline() {
        for tool in [crate::tools::Tool::Pick, crate::tools::Tool::Shape] {
            let mut app = App::headless();
            let clip = clip_frame(&mut app);
            app.toggle_clip_cloth(clip);
            app.select(vec![clip]);
            app.tool = tool;
            app.snap.off = true;
            let corner0 = |app: &App| {
                let s = app.doc().find_shape(clip).cloned().expect("clip");
                cloth_shape(&s).expect("cloth").corners[0]
            };
            let s = app.doc().find_shape(clip).cloned().expect("clip");
            let (_, h, corner) = app.cloth_corner_handles(&s)[0];
            // Taken on its handle, as a press there starts it: the corner
            // keeps its offset from the pointer.
            app.effect_node_drag = Some((clip, CLOTH_CORNER_BASE));
            app.effect_node_grab = corner - h;
            app.effect_node_stepped = false;
            // Along the bottom side, in two steps of the pointer.
            app.effect_node_drag_to(h + Vec2::new(5.0, 0.0));
            app.effect_node_drag_to(h + Vec2::new(12.0, 0.0));
            let c = corner0(&app);
            assert!((c - Point::new(12.0, 0.0)).hypot() < 0.5, "{tool:?} {c:?}");
            app.effect_node_drag = None;
            let _ = app.engine.undo();
            assert!(
                (corner0(&app) - Point::new(0.0, 0.0)).hypot() < 0.05,
                "{tool:?}"
            );
        }
    }
    /// A corner of the cloth put by hand slides onto the frame's outline
    /// and stays there; Automatic Corners gives the cloth its own again.
    #[test]
    fn a_cloth_corner_put_by_hand_slides_onto_the_outline() {
        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        app.toggle_clip_cloth(clip);
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        let own = cloth_shape(&s).expect("cloth").corners;
        // The frame is 60 x 40: its own corners first.
        assert!((own[0] - Point::new(0.0, 0.0)).hypot() < 0.05, "{own:?}");
        // Corner 0 dragged to a point just off the bottom side.
        let effects = move_cloth_corner(&s, 0, Vec2::new(15.0, -3.0)).expect("effects");
        app.run(Command::SetEffects {
            shape: clip,
            effects,
        });
        assert_eq!(app.clip_cloth(clip), Some((12, 12, false, true)));
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        let c = cloth_shape(&s).expect("cloth");
        assert!(
            (c.corners[0] - Point::new(15.0, 0.0)).hypot() < 0.05,
            "{:?}",
            c.corners
        );
        assert!(
            (c.corners[2] - Point::new(60.0, 40.0)).hypot() < 0.05,
            "{:?}",
            c.corners
        );
        // Its handle follows it, just below the bottom side.
        let (_, h, corner) = corner_handle_points(&s, 1.0)[0];
        let (h, corner) = (s.transform.inverse() * h, s.transform.inverse() * corner);
        assert!(
            (corner - Point::new(15.0, 0.0)).hypot() < 0.05,
            "{corner:?}"
        );
        assert!(h.y < -0.5, "{h:?}");
        // Its set square runs along the two sides leaving it: rightwards
        // along the bottom, and back along the outline to the left.
        let (a, b) = corner_arms(&c)[0];
        assert!(a.x > 15.0 && a.y.abs() < 0.05, "{a:?}");
        assert!(b.x < 15.0, "{b:?}");
        app.auto_clip_cloth_corners(clip);
        assert_eq!(app.clip_cloth(clip), Some((12, 12, false, false)));
    }

    /// Cloth on, a finer grid, a pulled point, Smooth Out and off: each
    /// one undo step, the pulls kept by the finer grid and cleared by
    /// Smooth Out.
    #[test]
    fn the_cloth_turns_on_takes_a_grid_and_smooths_out() {
        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        assert!(app.clip_cloth(clip).is_none());
        app.toggle_clip_cloth(clip);
        assert_eq!(app.clip_cloth(clip), Some((12, 12, false, false)));
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        let nodes = cloth_nodes(&s);
        // The inner points of a 12 x 12 grid (the corner handles, which
        // lie off the corners, come from corner_handle_points).
        assert_eq!(nodes.len(), 11 * 11);
        assert_eq!(corner_handle_points(&s, 1.0).len(), 4);
        // Pull the middle point, as a drag with the Shape tool does.
        let mid = CLOTH_NODE_BASE + 6 * 13 + 6;
        assert!(nodes.iter().any(|(k, _)| *k == mid));
        let mut effects = s.effects.clone();
        pull_cloth_node(&mut effects, mid - CLOTH_NODE_BASE, Vec2::new(4.0, 0.0));
        app.run(Command::SetEffects {
            shape: clip,
            effects,
        });
        assert_eq!(app.clip_cloth(clip), Some((12, 12, true, false)));
        app.set_clip_cloth_cells(clip, 24, 24);
        assert_eq!(app.clip_cloth(clip), Some((24, 24, true, false)));
        app.smooth_out_clip_cloth(clip);
        assert_eq!(app.clip_cloth(clip), Some((24, 24, false, false)));
        app.undo();
        assert_eq!(app.clip_cloth(clip), Some((24, 24, true, false)));
        app.toggle_clip_cloth(clip);
        assert!(app.clip_cloth(clip).is_none());
    }

    /// A wrinkle drawn over the cloth is kept in the frame's own terms, with
    /// the default width and strength; its handle in the middle of its line
    /// is taken by the Shape tool, moves the whole wrinkle, and the wrinkle
    /// settings and Remove act on it.
    #[test]
    fn a_drawn_wrinkle_is_kept_set_moved_and_removed() {
        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        app.toggle_clip_cloth(clip);
        app.select(vec![clip]);
        assert!(app.clip_cloth_wrinkle(clip).is_none());
        app.add_clip_cloth_wrinkle(
            clip,
            &[
                Point::new(10.0, 5.0),
                Point::new(12.0, 20.0),
                Point::new(10.0, 35.0),
            ],
        );
        let (k, w, st) = app.clip_cloth_wrinkle(clip).expect("wrinkle");
        assert_eq!(k, 0);
        assert!((w - tracedraw_core::cloth::WRINKLE_WIDTH).abs() < 1e-12);
        assert!((st - tracedraw_core::cloth::WRINKLE_STRENGTH).abs() < 1e-12);
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        let handles = wrinkle_handles(&s);
        assert_eq!(handles.len(), 1);
        assert!(
            (handles[0].1 - Point::new(12.0, 20.0)).hypot() < 1.0,
            "{handles:?}"
        );
        app.tool = crate::tools::Tool::Shape;
        assert_eq!(
            app.effect_node_at(handles[0].1),
            Some((clip, CLOTH_WRINKLE_BASE))
        );
        // Width and strength held in range.
        app.set_clip_cloth_wrinkle(clip, 0, 0.1, 5.0);
        let (_, w, st) = app.clip_cloth_wrinkle(clip).expect("wrinkle");
        assert!((w - 0.1).abs() < 1e-12);
        assert!((st - tracedraw_core::cloth::WRINKLE_MAX_STRENGTH).abs() < 1e-12);
        // Moved as a whole.
        let effects = move_cloth_wrinkle(&s, 0, Vec2::new(20.0, 0.0)).expect("move");
        app.run(Command::SetEffects {
            shape: clip,
            effects,
        });
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        let moved = wrinkle_handles(&s);
        assert!(
            (moved[0].1 - Point::new(32.0, 20.0)).hypot() < 1.0,
            "{moved:?}"
        );
        // A second one; then each removed.
        app.add_clip_cloth_wrinkle(clip, &[Point::new(50.0, 5.0), Point::new(50.0, 35.0)]);
        assert_eq!(app.clip_cloth_wrinkle(clip).map(|w| w.0), Some(1));
        app.remove_clip_cloth_wrinkle(clip, 0);
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        assert_eq!(cloth_wrinkles(&s).len(), 1);
        app.clear_clip_cloth_wrinkles(clip);
        assert!(app.clip_cloth_wrinkle(clip).is_none());
        let _ = app.engine.undo();
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        assert_eq!(cloth_wrinkles(&s).len(), 1);
    }

    /// A crease drawn across the cloth splits it into two faces; one that
    /// meets nothing at an end is kept but splits nothing; Alt takes the
    /// one under the pointer away; Draw Crease and Draw Wrinkle take turns.
    #[test]
    fn a_drawn_crease_splits_the_cloth_into_faces() {
        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        app.toggle_clip_cloth(clip);
        app.select(vec![clip]);
        app.toggle_cloth_crease_drawing(clip);
        assert!(app.cloth_drawing(clip, true) && !app.cloth_drawing(clip, false));
        app.toggle_cloth_wrinkle_drawing(clip);
        assert!(app.cloth_drawing(clip, false) && !app.cloth_drawing(clip, true));
        app.toggle_cloth_crease_drawing(clip);
        app.add_clip_cloth_pen_crease(
            clip,
            &[
                Point::new(30.0, -1.0),
                Point::new(31.0, 20.0),
                Point::new(30.0, 41.0),
            ],
            &[],
        );
        app.add_clip_cloth_pen_crease(clip, &[Point::new(45.0, 15.0), Point::new(45.0, 25.0)], &[]);
        assert_eq!(app.clip_cloth_creases(clip), 2);
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        let c = cloth_shape(&s).expect("cloth");
        assert!(c.crease_is_kept(0) && !c.crease_is_kept(1));
        assert_eq!(c.face_corners().len(), 2);
        assert_eq!(crease_near(&s, &[Point::new(45.0, 20.0)], 2.0), Some(1));
        app.remove_clip_cloth_creases(clip, &[1]);
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        assert_eq!(cloth_creases(&s).len(), 1);
        app.clear_clip_cloth_creases(clip);
        assert_eq!(app.clip_cloth_creases(clip), 0);
        let _ = app.engine.undo();
        assert_eq!(app.clip_cloth_creases(clip), 1);
        app.stop_cloth_wrinkle_drawing();
        assert!(!app.cloth_drawing(clip, true));
    }

    /// While Draw Crease is on, each face of a creased cloth has a label;
    /// a name given a face is kept in the file, moves off a face that had
    /// it, and goes with No Name, one undo step each. A cloth with no
    /// names given keeps none.
    #[test]
    fn faces_of_a_cloth_are_named_and_unnamed() {
        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        app.toggle_clip_cloth(clip);
        app.select(vec![clip]);
        let shape = |app: &App| app.doc().find_shape(clip).cloned().expect("clip");
        assert!(face_labels(&shape(&app)).is_empty() || face_labels(&shape(&app)).len() == 1);
        app.add_clip_cloth_pen_crease(clip, &[Point::new(30.0, -1.0), Point::new(30.0, 41.0)], &[]);
        let labels = face_labels(&shape(&app));
        assert_eq!(labels.len(), 2);
        assert!(labels.iter().all(|l| l.name.is_none()));
        assert!(cloth_face_names(&shape(&app)).is_empty());
        let (a, b) = (labels[0].face, labels[1].face);
        app.set_clip_cloth_face_name(clip, a, Some(cloth::FaceName::Front));
        let name_of = |app: &App, k: usize| {
            face_labels(&shape(app))
                .iter()
                .find(|l| l.face == k)
                .and_then(|l| l.name)
        };
        assert_eq!(name_of(&app, a), Some(cloth::FaceName::Front));
        assert_eq!(cloth_face_names(&shape(&app)).len(), 1);
        // The name moves to the other face.
        app.set_clip_cloth_face_name(clip, b, Some(cloth::FaceName::Front));
        assert_eq!(
            (name_of(&app, a), name_of(&app, b)),
            (None, Some(cloth::FaceName::Front))
        );
        app.set_clip_cloth_face_name(clip, a, Some(cloth::FaceName::Right));
        assert_eq!(cloth_face_names(&shape(&app)).len(), 2);
        app.set_clip_cloth_face_name(clip, a, None);
        assert_eq!(name_of(&app, a), None);
        let _ = app.engine.undo();
        assert_eq!(name_of(&app, a), Some(cloth::FaceName::Right));
        // A label is found under the pointer at its middle, at any zoom.
        let l = face_labels(&shape(&app))
            .into_iter()
            .find(|l| l.face == a)
            .expect("label");
        assert_eq!(
            face_label_at(&shape(&app), l.at, 1.0).map(|x| x.face),
            Some(a)
        );
        assert_eq!(
            face_label_at(&shape(&app), l.at, 8.0).map(|x| x.face),
            Some(a)
        );
    }

    /// Draw Crease's pen puts a crease through the points clicked, the
    /// stretch after a dragged point bent; Backspace and Esc take back a
    /// point and the whole crease, and a crease of one point is no crease.
    #[test]
    fn the_crease_pen_draws_straight_and_bent_stretches() {
        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        app.toggle_clip_cloth(clip);
        app.select(vec![clip]);
        app.toggle_cloth_crease_drawing(clip);
        app.cloth_pen_add(Point::new(30.0, -1.0), 0.1);
        app.cloth_pen_add(Point::new(30.0, -1.0), 0.1);
        assert_eq!(
            app.cloth_pen.len(),
            1,
            "a second click on the same spot puts no point"
        );
        app.finish_cloth_pen();
        assert_eq!(app.clip_cloth_creases(clip), 0);
        app.cloth_pen_add(Point::new(30.0, -1.0), 0.1);
        app.cloth_pen_add(Point::new(30.0, 20.0), 0.1);
        // That point dragged out sideways: the stretch after it bends.
        app.cloth_pen_out = Some(tracedraw_core::geometry::Vec2::new(6.0, 0.0));
        app.cloth_pen_add(Point::new(30.0, 41.0), 0.1);
        app.cloth_pen_add(Point::new(50.0, 41.0), 0.1);
        app.cloth_pen_back();
        assert_eq!((app.cloth_pen.len(), app.cloth_pen_bends.len()), (3, 2));
        app.finish_cloth_pen();
        assert!(app.cloth_pen.is_empty());
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        let creases = creases_on_page(&s);
        assert_eq!(creases.len(), 1);
        let c = &creases[0];
        assert_eq!(c.points.len(), 3);
        assert!(c.bend(0).is_none());
        let b = c.bend(1).expect("bent");
        assert!(
            (b.x - 36.0).abs() < 1e-6 && (b.y - 20.0).abs() < 1e-6,
            "{b:?}"
        );
        // Bent, it goes out to the side of its straight line.
        let mid = c.at(1, 0.5).expect("mid");
        assert!(mid.x > 31.0, "{mid:?}");
        assert!(cloth_shape(&s).expect("cloth").crease_is_kept(0));
        app.cloth_pen_add(Point::new(10.0, 10.0), 0.1);
        app.cancel_cloth_pen();
        app.stop_cloth_wrinkle_drawing();
        assert_eq!(app.clip_cloth_creases(clip), 1);
    }

    /// A cloth moved, scaled and turned on the page: Background and Sticker
    /// keep its contents on it, each way, for one object, a group and the
    /// whole cloth, and Undo puts each back.
    #[test]
    fn background_and_sticker_keep_the_contents_on_a_moved_cloth() {
        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        let m = Affine::translate((400.0, 150.0))
            * Affine::rotate(0.3)
            * Affine::scale_non_uniform(1.5, 0.8);
        app.run(Command::TransformShapes {
            shapes: vec![clip],
            transform: m,
        });
        // In a group moved on the page too, as in a drawing made by hand.
        let layer = app.active_layer().expect("layer");
        let other = app.engine.new_shape_id();
        let s = Shape::new(
            other,
            ShapeKind::Rect {
                rect: Rect::new(-50.0, -50.0, -40.0, -40.0),
                radius: 0.0,
                corners: None,
            },
        );
        app.run(Command::AddShape { layer, shape: s });
        app.select(vec![clip, other]);
        app.group_selection();
        let group = app.selection[0];
        app.run(Command::TransformShapes {
            shapes: vec![group],
            transform: Affine::translate((380.0, -20.0)) * Affine::scale(0.7),
        });
        let page = |app: &App, id: ShapeId| app.doc().shape_on_page(id).expect("shape").bounds();
        let frame_box = page(&app, clip);
        let inside = match &app.doc().find_shape(clip).expect("clip").kind {
            ShapeKind::ClipFrame { contents, .. } => contents[0].id,
            _ => panic!("not a clip frame"),
        };
        let flat = page(&app, inside);
        app.toggle_clip_cloth(clip);
        let near = |a: Rect, b: Rect| {
            (a.x0 - b.x0).abs() < 0.05
                && (a.y0 - b.y0).abs() < 0.05
                && (a.x1 - b.x1).abs() < 0.05
                && (a.y1 - b.y1).abs() < 0.05
        };
        let spread = page(&app, inside);
        assert!(near(spread, frame_box), "{spread:?} {frame_box:?}");
        app.select(vec![inside]);
        app.set_selection_cloth_background(false);
        assert!(
            near(page(&app, inside), flat),
            "{:?} {flat:?}",
            page(&app, inside)
        );
        app.set_selection_cloth_background(true);
        assert!(
            near(page(&app, inside), spread),
            "{:?} {spread:?}",
            page(&app, inside)
        );
        app.set_clip_cloth_background(clip, false);
        assert!(
            near(page(&app, inside), flat),
            "{:?} {flat:?}",
            page(&app, inside)
        );
        app.set_clip_cloth_background(clip, true);
        assert!(
            near(page(&app, inside), spread),
            "{:?} {spread:?}",
            page(&app, inside)
        );
        let _ = app.engine.undo();
        assert!(
            near(page(&app, inside), flat),
            "{:?} {flat:?}",
            page(&app, inside)
        );
        // Fit Contents stretches it over the cloth where the cloth is.
        app.select(vec![clip]);
        app.fit_clips_contents(&[clip], crate::ui::clip_bar::FitContents::Stretch);
        assert!(
            near(page(&app, inside), frame_box),
            "{:?} {frame_box:?}",
            page(&app, inside)
        );
    }

    /// An object in a group made a background, then the whole cloth made
    /// stickers: the object goes back to its size too; the whole cloth
    /// made a background again spreads the group as one.
    #[test]
    fn a_background_inside_a_group_follows_the_whole_cloth() {
        let mut app = App::headless();
        let layer = app.active_layer().expect("layer");
        let add = |app: &mut App, r: Rect| {
            let id = app.engine.new_shape_id();
            let s = Shape::new(
                id,
                ShapeKind::Rect {
                    rect: r,
                    radius: 0.0,
                    corners: None,
                },
            );
            app.run(Command::AddShape { layer, shape: s });
            id
        };
        let frame = add(&mut app, Rect::new(0.0, 0.0, 60.0, 40.0));
        let a = add(&mut app, Rect::new(10.0, 10.0, 20.0, 20.0));
        let b = add(&mut app, Rect::new(30.0, 10.0, 40.0, 20.0));
        app.select(vec![a, b]);
        app.group_selection();
        let group = app.selection[0];
        app.select(vec![frame]);
        app.objects_to_cloths();
        let page = |app: &App, id: ShapeId| app.doc().shape_on_page(id).expect("shape").bounds();
        app.place_inside(vec![group], frame);
        app.set_clip_cloth_background(frame, false);
        let small = page(&app, a);
        assert!((small.width() - 10.0).abs() < 1e-6, "{small:?}");
        app.select(vec![a]);
        app.set_selection_cloth_background(true);
        assert!(
            (page(&app, a).width() - 60.0).abs() < 0.05,
            "{:?}",
            page(&app, a)
        );
        assert_eq!(app.clip_cloth_role(frame), Some(false));
        app.set_clip_cloth_background(frame, false);
        let back = page(&app, a);
        assert!(
            (back.x0 - small.x0).abs() < 1e-6 && (back.x1 - small.x1).abs() < 1e-6,
            "{back:?} {small:?}"
        );
        app.set_clip_cloth_background(frame, true);
        let s = app.doc().find_shape(frame).cloned().expect("clip");
        assert_eq!(
            cloth_backgrounds(&s)
                .iter()
                .map(|g| g.id)
                .collect::<Vec<_>>(),
            vec![group]
        );
        assert!(
            (page(&app, group).width() - 60.0).abs() < 0.05,
            "{:?}",
            page(&app, group)
        );
    }

    /// A clip frame lying on a cloth (a picture cut to a circle) is one
    /// sticker or background: picked itself or by what it holds.
    #[test]
    fn a_clip_frame_on_a_cloth_switches_as_one() {
        let mut app = App::headless();
        let layer = app.active_layer().expect("layer");
        let add = |app: &mut App, r: Rect| {
            let id = app.engine.new_shape_id();
            let s = Shape::new(
                id,
                ShapeKind::Rect {
                    rect: r,
                    radius: 0.0,
                    corners: None,
                },
            );
            app.run(Command::AddShape { layer, shape: s });
            id
        };
        let frame = add(&mut app, Rect::new(0.0, 0.0, 60.0, 40.0));
        let circle = add(&mut app, Rect::new(10.0, 10.0, 20.0, 20.0));
        let picture = add(&mut app, Rect::new(12.0, 12.0, 18.0, 18.0));
        app.place_inside(vec![picture], circle);
        app.select(vec![frame]);
        app.objects_to_cloths();
        app.place_inside(vec![circle], frame);
        app.set_clip_cloth_background(frame, false);
        for picked in [circle, picture] {
            app.select(vec![picked]);
            assert_eq!(app.selection_cloth_role(), Some((frame, false)));
            app.set_selection_cloth_background(true);
            let s = app.doc().find_shape(frame).cloned().expect("cloth");
            assert_eq!(
                cloth_backgrounds(&s)
                    .iter()
                    .map(|g| g.id)
                    .collect::<Vec<_>>(),
                vec![circle]
            );
            assert_eq!(app.selection_cloth_role(), Some((frame, true)));
            app.set_selection_cloth_background(false);
            assert_eq!(app.selection_cloth_role(), Some((frame, false)));
        }
    }

    /// The contents a cloth is turned on over are its background, spread
    /// corner to corner; Sticker puts them back at the size and place they
    /// had and Background spreads them again, one step of undo each. With
    /// a crease, a background is printed on the net and a sticker folds
    /// from its face, so the two lie differently.
    #[test]
    fn background_and_sticker_switch_live() {
        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        let bounds = |app: &App| match &app.doc().find_shape(clip).expect("clip").kind {
            ShapeKind::ClipFrame { contents, .. } => contents[0].bounds(),
            _ => panic!("not a clip frame"),
        };
        let flat = bounds(&app);
        app.toggle_clip_cloth(clip);
        let spread = bounds(&app);
        assert!(
            (spread.x0 - 0.0).abs() < 0.05 && (spread.x1 - 60.0).abs() < 0.05,
            "{spread:?}"
        );
        assert!(
            (spread.y0 - 0.0).abs() < 0.05 && (spread.y1 - 40.0).abs() < 0.05,
            "{spread:?}"
        );
        // Undone, turning it on is one step: flat as it was, no cloth.
        let _ = app.engine.undo();
        assert_eq!(bounds(&app), flat);
        assert!(app.clip_cloth(clip).is_none());
        app.toggle_clip_cloth(clip);
        let inside = match &app.doc().find_shape(clip).expect("clip").kind {
            ShapeKind::ClipFrame { contents, .. } => contents[0].id,
            _ => panic!("not a clip frame"),
        };
        // Nothing picked on the cloth: no role to show.
        app.select(vec![clip]);
        assert_eq!(app.selection_cloth_role(), None);
        app.select(vec![inside]);
        assert_eq!(app.selection_cloth_role(), Some((clip, true)));
        app.add_clip_cloth_pen_crease(clip, &[Point::new(30.0, -1.0), Point::new(30.0, 41.0)], &[]);
        let laid = |app: &App| {
            let shown =
                tracedraw_core::live::evaluate(app.doc().find_shape(clip).expect("clip")).main;
            format!("{:?}", shown.kind)
        };
        let as_background = laid(&app);
        app.set_selection_cloth_background(false);
        assert_eq!(app.selection_cloth_role(), Some((clip, false)));
        let back = bounds(&app);
        assert!(
            (back.x0 - flat.x0).abs() < 1e-6 && (back.x1 - flat.x1).abs() < 1e-6,
            "{back:?}"
        );
        assert!(
            (back.y0 - flat.y0).abs() < 1e-6 && (back.y1 - flat.y1).abs() < 1e-6,
            "{back:?}"
        );
        assert_ne!(laid(&app), as_background);
        let _ = app.engine.undo();
        assert_eq!(app.selection_cloth_role(), Some((clip, true)));
        assert_eq!(laid(&app), as_background);
        app.set_selection_cloth_background(false);
        app.set_selection_cloth_background(true);
        let again = bounds(&app);
        assert!(
            (again.x0 - 0.0).abs() < 0.05 && (again.x1 - 60.0).abs() < 0.05,
            "{again:?}"
        );
        assert_eq!(app.selection_cloth_role(), Some((clip, true)));
        let _ = app.engine.undo();
        assert_eq!(app.selection_cloth_role(), Some((clip, false)));
        // From the cloth's own bar: everything on it at once.
        assert_eq!(app.clip_cloth_role(clip), Some(false));
        app.set_clip_cloth_background(clip, true);
        assert_eq!(app.clip_cloth_role(clip), Some(true));
        let all = bounds(&app);
        assert!(
            (all.x0 - 0.0).abs() < 0.05 && (all.x1 - 60.0).abs() < 0.05,
            "{all:?}"
        );
        app.set_clip_cloth_background(clip, false);
        assert_eq!(app.clip_cloth_role(clip), Some(false));
        let _ = app.engine.undo();
        assert_eq!(app.clip_cloth_role(clip), Some(true));
    }

    /// A corner of a face, while Draw Crease is on, is dragged along the
    /// face's outline (one undo step), the other face keeping its own; a
    /// corner on a point of a crease is the crease's to move; a
    /// double-click gives the face back the corners it chooses.
    #[test]
    fn a_corner_of_a_face_is_moved_by_hand_and_given_back() {
        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        app.toggle_clip_cloth(clip);
        app.select(vec![clip]);
        app.toggle_cloth_crease_drawing(clip);
        app.add_clip_cloth_pen_crease(
            clip,
            &[Point::new(30.0, -1.0), Point::new(30.0, 41.0)],
            &[None],
        );
        let shape = |app: &App| app.doc().find_shape(clip).cloned().expect("clip");
        let s = shape(&app);
        let before = face_corners_on_page(&s);
        assert_eq!(before.len(), 2);
        assert_eq!(
            face_corner_at(&s, Point::new(30.0, 0.5), 2.0),
            None,
            "a crease's point"
        );
        let (face, corner) = face_corner_at(&s, Point::new(0.5, 0.5), 2.0).expect("a corner");
        let other = 1 - face;
        app.move_clip_cloth_face_corner(FaceCornerGrab {
            clip,
            face,
            corner,
            to: Point::new(-3.0, 15.0),
        });
        let s = shape(&app);
        assert_eq!(cloth_face_corners(&s).len(), 1);
        let after = face_corners_on_page(&s);
        assert!(
            after[face]
                .iter()
                .any(|p| (p.x - 0.0).abs() < 1e-6 && (p.y - 15.0).abs() < 1e-6),
            "{:?}",
            after[face]
        );
        assert_eq!(after[other], before[other]);
        // Given back by a double-click's action, then the move undone too.
        app.reset_clip_cloth_face_corners(clip, face);
        assert!(cloth_face_corners(&shape(&app)).is_empty());
        assert_eq!(face_corners_on_page(&shape(&app)), before);
        let _ = app.engine.undo();
        assert_eq!(cloth_face_corners(&shape(&app)).len(), 1);
        let _ = app.engine.undo();
        assert_eq!(face_corners_on_page(&shape(&app)), before);
    }

    /// A crease drawn is changed afterwards: a point moved, a straight
    /// stretch bent through the pointer and made straight again, each one
    /// step of undo, and Alt takes it away.
    #[test]
    fn a_crease_drawn_is_moved_bent_and_straightened() {
        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        app.toggle_clip_cloth(clip);
        app.select(vec![clip]);
        app.toggle_cloth_crease_drawing(clip);
        app.add_clip_cloth_pen_crease(
            clip,
            &[Point::new(30.0, -1.0), Point::new(30.0, 41.0)],
            &[None],
        );
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        assert_eq!(
            crease_part_at(&s, Point::new(30.5, 40.5), 2.0),
            Some((0, CreasePart::Point(1)))
        );
        assert_eq!(
            crease_part_at(&s, Point::new(31.0, 20.0), 2.0),
            Some((0, CreasePart::Stretch(0)))
        );
        assert_eq!(crease_part_at(&s, Point::new(40.0, 20.0), 2.0), None);
        app.move_clip_cloth_crease(CreaseGrab {
            clip,
            crease: 0,
            part: CreasePart::Stretch(0),
            to: Point::new(38.0, 20.0),
        });
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        let c = &creases_on_page(&s)[0];
        let mid = c.at(0, 0.5).expect("mid");
        assert!(
            (mid.x - 38.0).abs() < 1e-6 && (mid.y - 20.0).abs() < 1e-6,
            "{mid:?}"
        );
        // The bent stretch is found where it now runs, not where it was.
        assert_eq!(
            crease_part_at(&s, Point::new(38.0, 20.0), 2.0),
            Some((0, CreasePart::Stretch(0)))
        );
        app.move_clip_cloth_crease(CreaseGrab {
            clip,
            crease: 0,
            part: CreasePart::Point(0),
            to: Point::new(20.0, -1.0),
        });
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        let c = &creases_on_page(&s)[0];
        assert!((c.points[0].x - 20.0).abs() < 1e-6, "{:?}", c.points[0]);
        assert!(c.bend(0).is_some());
        app.straighten_clip_cloth_crease(clip, 0, 0);
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        assert!(cloth_creases(&s)[0].bends.is_empty());
        let _ = app.engine.undo();
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        assert!(cloth_creases(&s)[0].bend(0).is_some());
        let _ = app.engine.undo();
        let s = app.doc().find_shape(clip).cloned().expect("clip");
        assert!((creases_on_page(&s)[0].points[0].x - 30.0).abs() < 1e-6);
        assert_eq!(crease_near(&s, &[Point::new(37.0, 20.0)], 2.0), Some(0));
        app.remove_clip_cloth_creases(clip, &[0]);
        assert_eq!(app.clip_cloth_creases(clip), 0);
    }

    /// A wrinkle drawn by hand keeps only the points its line needs, and
    /// while Draw Wrinkle is on the pointer is the freehand cross hair.
    #[test]
    fn a_drawn_wrinkle_keeps_few_points_and_shows_a_drawing_pointer() {
        let wavy: Vec<Point> = (0..=200)
            .map(|k| Point::new(k as f64 * 0.5, (k as f64 * 0.05).sin() * 10.0))
            .collect();
        let kept = simplify(&wavy, 0.5);
        assert!(kept.len() < 40, "{}", kept.len());
        assert_eq!(kept.first(), wavy.first());
        assert_eq!(kept.last(), wavy.last());
        let straight: Vec<Point> = (0..50)
            .map(|k| Point::new(k as f64, 2.0 * k as f64))
            .collect();
        assert_eq!(simplify(&straight, 0.1).len(), 2);

        let mut app = App::headless();
        let clip = clip_frame(&mut app);
        app.toggle_clip_cloth(clip);
        app.select(vec![clip]);
        let pointer = |app: &App| {
            crate::ui::cursors::for_tool_with_ctrl(app, false, false, false, false, None)
        };
        assert_ne!(
            pointer(&app),
            crate::ui::cursors::ToolCursor::Badge(crate::tools::Tool::Freehand)
        );
        app.toggle_cloth_wrinkle_drawing(clip);
        assert_eq!(
            pointer(&app),
            crate::ui::cursors::ToolCursor::Badge(crate::tools::Tool::Freehand)
        );
    }
}
