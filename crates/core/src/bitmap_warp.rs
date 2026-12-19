//! A picture put in perspective (#2691): its pixels resampled through the
//! perspective's projective map into a new picture covering the box the
//! warped picture takes, transparent outside it. The outline of a curve
//! is warped node by node (`live::perspective_in`); a picture has no
//! outline to warp, and it became an empty frame, so the picture went.
//!
//! Each pixel of the new picture is mapped back through the inverse map
//! into the picture and takes the colour there, mixed from the four
//! pixels around it (bilinear, on premultiplied colours, so a pixel next
//! to a transparent one does not darken). The results are kept for the
//! latest pictures and corners, since a frame asks for its objects many
//! times.

use crate::geometry::{Point, Rect};
use crate::SharedBytes;
use kurbo::Affine;

/// The most pixels a warped picture gets: four times its own, and never
/// more than this.
const MAX_PIXELS: u64 = 25_000_000;
/// Warped pictures kept.
const MEMORY: usize = 8;

/// A picture: its place (local space), size in pixels and PNG.
#[derive(Clone)]
pub struct Picture {
    pub rect: Rect,
    pub width_px: u32,
    pub height_px: u32,
    pub png: SharedBytes,
}

type Key = (usize, usize, [u64; 4], [u64; 6], [u64; 4], [u64; 8]);

static KEPT: std::sync::Mutex<Vec<(Key, SharedBytes, Option<Picture>)>> =
    std::sync::Mutex::new(Vec::new());

/// The picture `pic` (in a space `m` maps its local space to) seen
/// through the perspective that takes box `b` of that space onto
/// `corners`: a new picture in that space. `None` when the picture does
/// not decode or the map is not one.
pub fn perspective(pic: &Picture, m: Affine, b: Rect, corners: &[Point; 4]) -> Option<Picture> {
    let bits = |v: &[f64]| -> Vec<u64> { v.iter().map(|x| x.to_bits()).collect() };
    let r = pic.rect;
    let key: Key = (
        pic.png.addr(),
        pic.png.len(),
        bits(&[r.x0, r.y0, r.x1, r.y1]).try_into().ok()?,
        bits(&m.as_coeffs()).try_into().ok()?,
        bits(&[b.x0, b.y0, b.x1, b.y1]).try_into().ok()?,
        bits(&corners.iter().flat_map(|p| [p.x, p.y]).collect::<Vec<_>>())
            .try_into()
            .ok()?,
    );
    if let Ok(kept) = KEPT.lock() {
        if let Some((_, _, out)) = kept.iter().find(|(k, _, _)| *k == key) {
            return out.clone();
        }
    }
    let out = warp(pic, m, b, corners);
    if let Ok(mut kept) = KEPT.lock() {
        if kept.len() >= MEMORY {
            kept.remove(0);
        }
        // The picture's bytes are held with the key, so its address
        // names no other picture while the result is kept.
        kept.push((key, pic.png.clone(), out.clone()));
    }
    out
}

fn warp(pic: &Picture, m: Affine, b: Rect, corners: &[Point; 4]) -> Option<Picture> {
    let (sw, sh, src) = decode_rgba(&pic.png)?;
    if sw == 0 || sh == 0 || b.width() < 1e-9 || b.height() < 1e-9 {
        return None;
    }
    let r = pic.rect;
    if r.width() < 1e-12 || r.height() < 1e-12 || m.determinant().abs() < 1e-18 {
        return None;
    }
    let from = [
        Point::new(b.x0, b.y0),
        Point::new(b.x1, b.y0),
        Point::new(b.x1, b.y1),
        Point::new(b.x0, b.y1),
    ];
    let corners = crate::live::corners_apart(corners);
    let h = crate::live::homography(&from, &corners)?;
    let back = crate::live::homography(&corners, &from)?;
    let w_of = |p: Point| h[6] * p.x + h[7] * p.y + 1.0;
    let side = w_of(b.center()).signum();
    // The picture's corners where they go.
    let pts = [
        Point::new(r.x0, r.y0),
        Point::new(r.x1, r.y0),
        Point::new(r.x1, r.y1),
        Point::new(r.x0, r.y1),
    ];
    let mut out = Rect::new(f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in &pts {
        let q = m * *p;
        if w_of(q).signum() != side {
            // A corner past the horizon: no picture to make.
            return None;
        }
        let w = crate::live::map_homography(&h, q);
        out = Rect::new(
            out.x0.min(w.x),
            out.y0.min(w.y),
            out.x1.max(w.x),
            out.y1.max(w.y),
        );
    }
    if !(out.width() > 1e-9 && out.height() > 1e-9) || !out.width().is_finite() {
        return None;
    }
    // As many pixels to the unit as the picture has where it is placed.
    let area = {
        let q: Vec<Point> = pts.iter().map(|p| m * *p).collect();
        let mut a = 0.0;
        for i in 0..4 {
            let (p, n) = (q[i], q[(i + 1) % 4]);
            a += p.x * n.y - n.x * p.y;
        }
        (a / 2.0).abs()
    };
    let density = ((sw as f64 * sh as f64) / area.max(1e-12)).sqrt();
    let mut ow = (out.width() * density).ceil().max(1.0);
    let mut oh = (out.height() * density).ceil().max(1.0);
    let cap = (4 * u64::from(sw) * u64::from(sh)).clamp(1, MAX_PIXELS) as f64;
    if ow * oh > cap {
        let k = (cap / (ow * oh)).sqrt();
        ow = (ow * k).floor().max(1.0);
        oh = (oh * k).floor().max(1.0);
    }
    let (ow, oh) = (ow as usize, oh as usize);
    let inv = m.inverse();
    let mut px = vec![0u8; ow * oh * 4];
    let (fw, fh) = (sw as f64, sh as f64);
    for j in 0..oh {
        // Rows from the top (y up in local space).
        let y = out.y1 - (j as f64 + 0.5) / oh as f64 * out.height();
        for i in 0..ow {
            let x = out.x0 + (i as f64 + 0.5) / ow as f64 * out.width();
            let q = crate::live::map_homography(&back, Point::new(x, y));
            if w_of(q).signum() != side {
                continue;
            }
            let p = inv * q;
            // Pixel coordinates in the picture (rows from the top).
            let u = (p.x - r.x0) / r.width() * fw - 0.5;
            let v = (r.y1 - p.y) / r.height() * fh - 0.5;
            if !(u > -1.0 && v > -1.0 && u < fw && v < fh) {
                continue;
            }
            let c = sample(&src, sw as usize, sh as usize, u, v);
            let at = (j * ow + i) * 4;
            px[at..at + 4].copy_from_slice(&c);
        }
    }
    let png = encode_rgba(ow as u32, oh as u32, &px)?;
    Some(Picture {
        rect: out,
        width_px: ow as u32,
        height_px: oh as u32,
        png: png.into(),
    })
}

/// The picture `pic` brought into another space by `a` (which maps its
/// space to the new one): a new picture covering the box `a` takes it to,
/// transparent outside it, at as many pixels to the unit as it has. A
/// picture warped in a group's space is taken back so into the space of
/// a turned or slanted object of the group (#6572). `None` when it does
/// not decode or `a` does not invert.
pub fn transformed(pic: &Picture, a: Affine) -> Option<Picture> {
    let (sw, sh, src) = decode_rgba(&pic.png)?;
    let r = pic.rect;
    if sw == 0 || sh == 0 || r.width() < 1e-12 || r.height() < 1e-12 {
        return None;
    }
    if a.determinant().abs() < 1e-18 {
        return None;
    }
    let out = a.transform_rect_bbox(r);
    if !(out.width() > 1e-9 && out.height() > 1e-9) || !out.width().is_finite() {
        return None;
    }
    let area = r.width() * r.height() * a.determinant().abs();
    let density = ((sw as f64 * sh as f64) / area.max(1e-12)).sqrt();
    let mut ow = (out.width() * density).ceil().max(1.0);
    let mut oh = (out.height() * density).ceil().max(1.0);
    let cap = (4 * u64::from(sw) * u64::from(sh)).clamp(1, MAX_PIXELS) as f64;
    if ow * oh > cap {
        let k = (cap / (ow * oh)).sqrt();
        ow = (ow * k).floor().max(1.0);
        oh = (oh * k).floor().max(1.0);
    }
    let (ow, oh) = (ow as usize, oh as usize);
    let inv = a.inverse();
    let mut px = vec![0u8; ow * oh * 4];
    let (fw, fh) = (sw as f64, sh as f64);
    for j in 0..oh {
        // Rows from the top (y up in the space).
        let y = out.y1 - (j as f64 + 0.5) / oh as f64 * out.height();
        for i in 0..ow {
            let x = out.x0 + (i as f64 + 0.5) / ow as f64 * out.width();
            let p = inv * Point::new(x, y);
            let u = (p.x - r.x0) / r.width() * fw - 0.5;
            let v = (r.y1 - p.y) / r.height() * fh - 0.5;
            if !(u > -1.0 && v > -1.0 && u < fw && v < fh) {
                continue;
            }
            let c = sample(&src, sw as usize, sh as usize, u, v);
            let at = (j * ow + i) * 4;
            px[at..at + 4].copy_from_slice(&c);
        }
    }
    let png = encode_rgba(ow as u32, oh as u32, &px)?;
    Some(Picture {
        rect: out,
        width_px: ow as u32,
        height_px: oh as u32,
        png: png.into(),
    })
}

/// Cells a side of the mesh a bent picture is drawn through.
const CELLS: usize = 48;
/// The same for a draft (see [`with_draft`]), each corner of the mesh
/// being worked out along the creases and wrinkles of a cloth.
const DRAFT_CELLS: usize = 32;

/// The last of them: the density of a draft (0: full quality).
type BentKey = (usize, usize, [u64; 4], [u64; 6], u64, u64);

static BENT: std::sync::Mutex<Vec<(BentKey, SharedBytes, Option<Picture>)>> =
    std::sync::Mutex::new(Vec::new());

/// Pictures bent for a draft (see [`with_draft`]), apart from the others:
/// a drag makes new ones at each step and pushed the page's own out.
static BENT_DRAFT: std::sync::Mutex<Vec<(BentKey, SharedBytes, Option<Picture>)>> =
    std::sync::Mutex::new(Vec::new());
/// How many of them are kept.
const DRAFT_MEMORY: usize = 32;

thread_local! {
    static DRAFT: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}

/// Run `f` with the pictures it bends made only as fine as `density`
/// pixels to a unit of the bent object's space: the quick picture of an
/// object being dragged needs no more than the screen shows, and a photo
/// of millions of pixels bent whole at each step of the pointer dragged
/// in jerks. What `f` works out is kept apart (see
/// [`crate::live::evaluate`]) and never reaches the page, a file or an
/// export. Threads `f` starts with [`crate::workers::spawn_scoped`] work
/// the same way.
pub fn with_draft<T>(density: Option<f64>, f: impl FnOnce() -> T) -> T {
    struct Back(Option<f64>);
    impl Drop for Back {
        fn drop(&mut self) {
            DRAFT.with(|d| d.set(self.0));
        }
    }
    let density = density.filter(|d| d.is_finite() && *d > 0.0);
    let _back = Back(DRAFT.with(|d| d.replace(density)));
    f()
}

/// The density this thread bends pictures at for a draft, if it draws one.
pub(crate) fn draft() -> Option<f64> {
    DRAFT.with(|d| d.get())
}

/// Forget the pictures bent for drafts.
pub(crate) fn forget_drafts() {
    BENT_DRAFT.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// The pixels of the last few pictures bent, kept while they are bent
/// again and again (a cloth's corner, fold or wrinkle being dragged): the
/// picture is read from its PNG once, not on every step.
type Decoded = std::sync::Arc<(u32, u32, Vec<u8>)>;
/// A picture's bytes (address and length) and how many times it was halved.
type PixelsKey = (usize, usize, u32);
type KeptPixels = (PixelsKey, SharedBytes, Decoded);
static DECODED: std::sync::Mutex<Vec<KeptPixels>> = std::sync::Mutex::new(Vec::new());
/// How many pictures' pixels are kept.
const DECODED_MEMORY: usize = 4;

/// The pixels of `png` halved `level` times, worked out once and kept (see
/// [`DECODED`]).
fn decoded(png: &SharedBytes, level: u32) -> Option<Decoded> {
    let k = (png.addr(), png.len(), level);
    if let Ok(mut kept) = DECODED.lock() {
        if let Some(i) = kept.iter().position(|(kk, _, _)| *kk == k) {
            // The one used last goes last.
            let hit = kept.remove(i);
            let d = hit.2.clone();
            kept.push(hit);
            return Some(d);
        }
    }
    // From the picture itself when it is kept, read from its PNG if not.
    let whole = (png.addr(), png.len(), 0);
    let kept_whole = (level > 0)
        .then(|| DECODED.lock().ok())
        .flatten()
        .and_then(|kept| {
            kept.iter()
                .find(|(kk, _, _)| *kk == whole)
                .map(|e| e.2.clone())
        });
    let (mut pixels, level) = match kept_whole {
        Some(d) => (halved(d.0, d.1, &d.2), level - 1),
        None => (decode_rgba(png)?, level),
    };
    for _ in 0..level {
        pixels = halved(pixels.0, pixels.1, &pixels.2);
    }
    let d: Decoded = std::sync::Arc::new(pixels);
    if let Ok(mut kept) = DECODED.lock() {
        if kept.len() >= DECODED_MEMORY {
            kept.remove(0);
        }
        kept.push((k, png.clone(), d.clone()));
    }
    Some(d)
}

/// The `w` x `h` pixels `px` at half the size, each the mean of the four it
/// covers, on premultiplied colours.
fn halved(w: u32, h: u32, px: &[u8]) -> (u32, u32, Vec<u8>) {
    let (ow, oh) = (w.div_ceil(2), h.div_ceil(2));
    let (wu, hu, line) = (w as usize, h as usize, ow as usize * 4);
    let mut out = vec![0u8; line * oh as usize];
    let halve_row = |y: usize, row: &mut [u8]| {
        let (r0, r1) = (2 * y * wu, (2 * y + 1).min(hu - 1) * wu);
        for (x, to) in row.chunks_exact_mut(4).enumerate() {
            let (c0, c1) = (2 * x, (2 * x + 1).min(wu - 1));
            let (mut sum, mut a) = ([0u32; 3], 0u32);
            for at in [r0 + c0, r0 + c1, r1 + c0, r1 + c1] {
                let p = &px[at * 4..at * 4 + 4];
                let alpha = u32::from(p[3]);
                a += alpha;
                for (s, c) in sum.iter_mut().zip(p) {
                    *s += u32::from(*c) * alpha;
                }
            }
            for (to, s) in to.iter_mut().zip(sum) {
                *to = (s + a / 2).checked_div(a).unwrap_or(0) as u8;
            }
            to[3] = ((a + 2) / 4) as u8;
        }
    };
    // Each thread a band of rows: the first step of a drag waits for it.
    let band = (oh as usize).div_ceil(threads_for(out.len() / 4)).max(1);
    std::thread::scope(|scope| {
        let tasks: Vec<_> = out
            .chunks_mut((band * line).max(1))
            .enumerate()
            .map(|(k, rows)| {
                let halve_row = &halve_row;
                crate::workers::spawn_scoped(scope, move || {
                    for (i, row) in rows.chunks_exact_mut(line).enumerate() {
                        halve_row(k * band + i, row);
                    }
                })
            })
            .collect();
        for t in tasks {
            let _ = t.join();
        }
    });
    (ow, oh, out)
}

/// How many threads a picture of `pixels` is worked out on: one for a
/// small one, quicker done than shared out.
fn threads_for(pixels: usize) -> usize {
    if pixels < 250_000 {
        return 1;
    }
    std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .clamp(1, 16)
}

/// Forget every kept turned and bent picture, and the source pictures
/// they keep alive (when the last drawing closes, #5513).
pub fn forget_kept() {
    KEPT.lock().unwrap_or_else(|e| e.into_inner()).clear();
    BENT.lock().unwrap_or_else(|e| e.into_inner()).clear();
    DECODED.lock().unwrap_or_else(|e| e.into_inner()).clear();
    forget_drafts();
}

/// The picture `pic` (in a space `m` maps its local space to) bent by
/// `map`, a warp of that space such as an envelope (#3608): a new picture
/// in that space covering where the warp takes it, transparent outside.
/// The picture is cut into a fine mesh whose corners go through `map`, and
/// each cell's pixels are taken from the picture between its corners.
/// `key` names the warp, so a frame asking again gets the kept result.
pub fn bend(pic: &Picture, m: Affine, key: u64, map: &dyn Fn(Point) -> Point) -> Option<Picture> {
    bend_seen(pic, m, key, None, map)
}

/// [`bend`], where only what falls in `seen` (in the bent space) shows, as
/// on one face of a cloth: a draft (see [`with_draft`]) is worked out
/// there alone, not the whole photo for every face. `key` names it too.
pub(crate) fn bend_seen(
    pic: &Picture,
    m: Affine,
    key: u64,
    seen: Option<Rect>,
    map: &dyn Fn(Point) -> Point,
) -> Option<Picture> {
    let bits = |v: &[f64]| -> Vec<u64> { v.iter().map(|x| x.to_bits()).collect() };
    let r = pic.rect;
    let k: BentKey = (
        pic.png.addr(),
        pic.png.len(),
        bits(&[r.x0, r.y0, r.x1, r.y1]).try_into().ok()?,
        bits(&m.as_coeffs()).try_into().ok()?,
        key,
        draft().map_or(0, f64::to_bits),
    );
    let (all, memory) = match draft() {
        Some(_) => (&BENT_DRAFT, DRAFT_MEMORY),
        None => (&BENT, MEMORY),
    };
    if let Ok(mut kept) = all.lock() {
        if let Some(i) = kept.iter().position(|(kk, _, _)| *kk == k) {
            // The one asked for last goes last: the pictures that stay
            // still are not pushed out by the one being dragged.
            let hit = kept.remove(i);
            let out = hit.2.clone();
            kept.push(hit);
            return out;
        }
    }
    let out = bend_now(pic, m, map, draft(), seen);
    if let Ok(mut kept) = all.lock() {
        if kept.len() >= memory {
            kept.remove(0);
        }
        kept.push((k, pic.png.clone(), out.clone()));
    }
    out
}

/// [`bend`] worked out, with no more than `draft` pixels to a unit of the
/// bent space when it is given.
fn bend_now(
    pic: &Picture,
    m: Affine,
    map: &dyn Fn(Point) -> Point,
    draft: Option<f64>,
    seen: Option<Rect>,
) -> Option<Picture> {
    let r = pic.rect;
    // As many pixels to the unit as the picture has where it is placed.
    let placed = (m.determinant() * r.area()).abs();
    let own = ((f64::from(pic.width_px) * f64::from(pic.height_px)) / placed.max(1e-12)).sqrt();
    let seen = seen.filter(|_| draft.is_some());
    let draft = draft.filter(|d| *d < own);
    // Taken from pixels about as fine as those wanted: from finer ones, one
    // in many was picked and the picture crawled as it went.
    let level = draft.map_or(0, |d| (own / d).log2().floor().clamp(0.0, 12.0) as u32);
    let pixels = decoded(&pic.png, level)?;
    let (sw, sh, src) = (pixels.0, pixels.1, &pixels.2[..]);
    if sw == 0 || sh == 0 || r.width() < 1e-12 || r.height() < 1e-12 {
        return None;
    }
    if m.determinant().abs() < 1e-18 {
        return None;
    }
    let n = if draft.is_some() { DRAFT_CELLS } else { CELLS };
    let (fw, fh) = (sw as f64, sh as f64);
    // The mesh's corners where the warp takes them, with the pixel
    // position each comes from (rows from the top; y is up in local space).
    let mut at = Vec::with_capacity((n + 1) * (n + 1));
    let mut out = Rect::new(f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for j in 0..=n {
        let fy = j as f64 / n as f64;
        for i in 0..=n {
            let fx = i as f64 / n as f64;
            let p = Point::new(r.x0 + fx * r.width(), r.y0 + fy * r.height());
            let q = map(m * p);
            if !(q.x.is_finite() && q.y.is_finite()) {
                return None;
            }
            out = Rect::new(
                out.x0.min(q.x),
                out.y0.min(q.y),
                out.x1.max(q.x),
                out.y1.max(q.y),
            );
            at.push((q, fx * fw, (1.0 - fy) * fh));
        }
    }
    if !(out.width() > 1e-9 && out.height() > 1e-9) {
        return None;
    }
    // A little past what is seen, for a blur to take its colours from.
    if let Some(seen) = seen {
        let past = seen.width().max(seen.height()) * 0.05;
        let part = out.intersect(seen.inflate(past, past));
        // Nothing of it seen: one clear pixel, where it lies.
        if !(part.width() > 1e-9 && part.height() > 1e-9) {
            return Some(Picture {
                rect: out,
                width_px: 1,
                height_px: 1,
                png: encode_rgba(1, 1, &[0; 4])?.into(),
            });
        }
        out = part;
    }
    let density = draft.unwrap_or_else(|| ((fw * fh) / placed.max(1e-12)).sqrt());
    let mut ow = (out.width() * density).ceil().max(1.0);
    let mut oh = (out.height() * density).ceil().max(1.0);
    let cap = (4 * u64::from(sw) * u64::from(sh)).clamp(1, MAX_PIXELS) as f64;
    if ow * oh > cap {
        let k = (cap / (ow * oh)).sqrt();
        ow = (ow * k).floor().max(1.0);
        oh = (oh * k).floor().max(1.0);
    }
    let (ow, oh) = (ow as usize, oh as usize);
    // The mesh in the new picture's pixels (rows from the top).
    let to_px = |q: Point| {
        (
            (q.x - out.x0) / out.width() * ow as f64,
            (out.y1 - q.y) / out.height() * oh as f64,
        )
    };
    // Each triangle of the mesh: its corners in the new picture's pixels
    // and the source pixel each comes from.
    let mut tris: Vec<[(f64, f64, f64, f64); 3]> = Vec::with_capacity(2 * n * n);
    let corner = |k: usize| {
        let (x, y) = to_px(at[k].0);
        (x, y, at[k].1, at[k].2)
    };
    for j in 0..n {
        for i in 0..n {
            let v00 = j * (n + 1) + i;
            let (v10, v01, v11) = (v00 + 1, v00 + n + 1, v00 + n + 2);
            tris.push([corner(v00), corner(v10), corner(v11)]);
            tris.push([corner(v00), corner(v11), corner(v01)]);
        }
    }
    let mut px = vec![0u8; ow * oh * 4];
    let src = Source {
        px: src,
        w: sw as usize,
        h: sh as usize,
    };
    // A large picture is drawn in bands of rows, each on its own thread
    // (a photo of millions of pixels took a quarter of a second on one).
    let threads = threads_for(ow * oh);
    let band = oh.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let tasks: Vec<_> = px
            .chunks_mut(band * ow * 4)
            .enumerate()
            .map(|(k, rows)| {
                let (tris, src) = (&tris, &src);
                crate::workers::spawn_scoped(scope, move || {
                    let y0 = k * band;
                    for t in tris {
                        draw_triangle(rows, ow, y0, y0 + rows.len() / (ow * 4), t, src);
                    }
                })
            })
            .collect();
        for t in tasks {
            let _ = t.join();
        }
    });
    // A draft is read back once and dropped: packing it took longer than
    // bending it.
    let pack = match draft {
        Some(_) => png::Compression::NoCompression,
        None => png::Compression::Fast,
    };
    let png = encode_packed(ow as u32, oh as u32, &px, pack)?;
    Some(Picture {
        rect: out,
        width_px: ow as u32,
        height_px: oh as u32,
        png: png.into(),
    })
}

/// A picture's pixels (8-bit RGBA, rows from the top) and its size.
struct Source<'a> {
    px: &'a [u8],
    w: usize,
    h: usize,
}

/// Draws the triangle `t` (corners in the new picture's pixels, each with
/// the source pixel it comes from) into `rows`, the rows `y0` to `y1` of a
/// picture `ow` pixels wide, taking its pixels from `src`.
fn draw_triangle(
    rows: &mut [u8],
    ow: usize,
    y0: usize,
    y1: usize,
    t: &[(f64, f64, f64, f64); 3],
    src: &Source,
) {
    let [(ax, ay, au, av), (bx, by, bu, bv), (cx, cy, cu, cv)] = *t;
    let d = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy);
    if d.abs() < 1e-12 {
        return;
    }
    let x0 = (ax.min(bx).min(cx) - 0.5).floor().max(0.0) as usize;
    let ty0 = ((ay.min(by).min(cy) - 0.5).floor().max(0.0) as usize).max(y0);
    let x1 = ((ax.max(bx).max(cx) + 0.5).ceil().max(0.0) as usize).min(ow);
    let ty1 = ((ay.max(by).max(cy) + 0.5).ceil().max(0.0) as usize).min(y1);
    for y in ty0..ty1 {
        let py = y as f64 + 0.5;
        for x in x0..x1 {
            let pxl = x as f64 + 0.5;
            let wa = ((by - cy) * (pxl - cx) + (cx - bx) * (py - cy)) / d;
            let wb = ((cy - ay) * (pxl - cx) + (ax - cx) * (py - cy)) / d;
            let wc = 1.0 - wa - wb;
            let e = -1e-9;
            if wa < e || wb < e || wc < e {
                continue;
            }
            let u = wa * au + wb * bu + wc * cu - 0.5;
            let v = wa * av + wb * bv + wc * cv - 0.5;
            let col = sample(src.px, src.w, src.h, u, v);
            let o = ((y - y0) * ow + x) * 4;
            rows[o..o + 4].copy_from_slice(&col);
        }
    }
}

/// The colour at pixel position (`u`, `v`) (pixel centres at whole
/// numbers), mixed from the four pixels around it on premultiplied
/// colours; outside the picture is transparent, so its edge fades over
/// half a pixel.
fn sample(src: &[u8], w: usize, h: usize, u: f64, v: f64) -> [u8; 4] {
    let (x0, y0) = (u.floor(), v.floor());
    let (fx, fy) = (u - x0, v - y0);
    let mut acc = [0.0f64; 4];
    for (dx, dy, k) in [
        (0, 0, (1.0 - fx) * (1.0 - fy)),
        (1, 0, fx * (1.0 - fy)),
        (0, 1, (1.0 - fx) * fy),
        (1, 1, fx * fy),
    ] {
        let (x, y) = (x0 as i64 + dx, y0 as i64 + dy);
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 || k == 0.0 {
            continue;
        }
        let at = (y as usize * w + x as usize) * 4;
        let a = f64::from(src[at + 3]) / 255.0;
        acc[0] += f64::from(src[at]) * a * k;
        acc[1] += f64::from(src[at + 1]) * a * k;
        acc[2] += f64::from(src[at + 2]) * a * k;
        acc[3] += a * k;
    }
    if acc[3] <= 1e-9 {
        return [0, 0, 0, 0];
    }
    let a = acc[3];
    [
        (acc[0] / a).round().clamp(0.0, 255.0) as u8,
        (acc[1] / a).round().clamp(0.0, 255.0) as u8,
        (acc[2] / a).round().clamp(0.0, 255.0) as u8,
        (a * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

/// The PNG's pixels as 8-bit RGBA, rows from the top.
pub fn decode_rgba(png: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut d = png::Decoder::new(std::io::Cursor::new(png));
    d.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = d.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width, info.height);
    if info.color_type == png::ColorType::Rgba {
        buf.truncate(info.buffer_size());
        return Some((w, h, buf));
    }
    let n = (w as usize) * (h as usize);
    let line = info.line_size;
    let mut out = Vec::with_capacity(n * 4);
    for row in 0..h as usize {
        let data = &buf[row * line..(row + 1) * line];
        match info.color_type {
            png::ColorType::Rgb => {
                for p in data[..w as usize * 3].chunks_exact(3) {
                    out.extend_from_slice(&[p[0], p[1], p[2], 255]);
                }
            }
            png::ColorType::GrayscaleAlpha => {
                for p in data[..w as usize * 2].chunks_exact(2) {
                    out.extend_from_slice(&[p[0], p[0], p[0], p[1]]);
                }
            }
            png::ColorType::Grayscale => {
                for &g in &data[..w as usize] {
                    out.extend_from_slice(&[g, g, g, 255]);
                }
            }
            png::ColorType::Indexed | png::ColorType::Rgba => return None,
        }
    }
    Some((w, h, out))
}

/// 8-bit RGBA pixels, rows from the top, as a PNG.
pub fn encode_rgba(w: u32, h: u32, px: &[u8]) -> Option<Vec<u8>> {
    encode_packed(w, h, px, png::Compression::Fast)
}

fn encode_packed(w: u32, h: u32, px: &[u8], pack: png::Compression) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.set_compression(pack);
        let mut wr = e.write_header().ok()?;
        wr.write_image_data(px).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: u32, h: u32, rect: Rect) -> Picture {
        // Left half red, right half blue, opaque.
        let mut px = Vec::new();
        for _ in 0..h {
            for x in 0..w {
                if x < w / 2 {
                    px.extend_from_slice(&[255, 0, 0, 255]);
                } else {
                    px.extend_from_slice(&[0, 0, 255, 255]);
                }
            }
        }
        Picture {
            rect,
            width_px: w,
            height_px: h,
            png: encode_rgba(w, h, &px).expect("png").into(),
        }
    }

    fn at(p: &Picture, x: f64, y: f64) -> [u8; 4] {
        let (w, h, px) = decode_rgba(&p.png).expect("decodes");
        let i = ((x - p.rect.x0) / p.rect.width() * w as f64) as usize;
        let j = ((p.rect.y1 - y) / p.rect.height() * h as f64) as usize;
        let k = (j.min(h as usize - 1) * w as usize + i.min(w as usize - 1)) * 4;
        [px[k], px[k + 1], px[k + 2], px[k + 3]]
    }

    /// The corners where they are: the same picture back.
    #[test]
    fn unmoved_corners_give_the_picture_back() {
        let rect = Rect::new(0.0, 0.0, 40.0, 20.0);
        let pic = picture(40, 20, rect);
        let c = [
            Point::new(0.0, 0.0),
            Point::new(40.0, 0.0),
            Point::new(40.0, 20.0),
            Point::new(0.0, 20.0),
        ];
        let out = perspective(&pic, Affine::IDENTITY, rect, &c).expect("warped");
        assert!((out.rect.x0 - 0.0).abs() < 1e-9 && (out.rect.x1 - 40.0).abs() < 1e-9);
        assert_eq!(at(&out, 5.0, 10.0), [255, 0, 0, 255]);
        assert_eq!(at(&out, 35.0, 10.0), [0, 0, 255, 255]);
    }

    /// The top pulled together: a trapezium, transparent beside its
    /// slanted sides, red on the left and blue on the right.
    #[test]
    fn a_narrowed_top_makes_a_trapezium() {
        let rect = Rect::new(0.0, 0.0, 100.0, 50.0);
        let pic = picture(100, 50, rect);
        let c = [
            Point::new(0.0, 0.0),
            Point::new(100.0, 0.0),
            Point::new(70.0, 50.0),
            Point::new(30.0, 50.0),
        ];
        let out = perspective(&pic, Affine::IDENTITY, rect, &c).expect("warped");
        assert!((out.rect.width() - 100.0).abs() < 1e-9, "{:?}", out.rect);
        // Near the top corners: outside the trapezium.
        assert_eq!(at(&out, 3.0, 48.0)[3], 0);
        assert_eq!(at(&out, 97.0, 48.0)[3], 0);
        // Inside: the picture's halves.
        assert_eq!(at(&out, 40.0, 45.0), [255, 0, 0, 255]);
        assert_eq!(at(&out, 60.0, 45.0), [0, 0, 255, 255]);
        assert_eq!(at(&out, 10.0, 3.0), [255, 0, 0, 255]);
        assert_eq!(at(&out, 90.0, 3.0), [0, 0, 255, 255]);
    }

    /// A warp that moves nothing gives the picture back; one that lifts
    /// the middle of the top bends the picture's top edge up into an arch
    /// and keeps its halves where they were (#3608).
    #[test]
    fn a_bent_picture_follows_the_warp() {
        let rect = Rect::new(0.0, 0.0, 100.0, 50.0);
        let pic = picture(100, 50, rect);
        let same = bend(&pic, Affine::IDENTITY, 1, &|p| p).expect("bent");
        assert!((same.rect.x1 - 100.0).abs() < 1e-9 && (same.rect.y1 - 50.0).abs() < 1e-9);
        assert_eq!(at(&same, 5.0, 25.0), [255, 0, 0, 255]);
        assert_eq!(at(&same, 95.0, 25.0), [0, 0, 255, 255]);
        // y grows by up to 20 at the middle of the top, none at its ends.
        let arch = |p: Point| {
            let lift = 20.0 * (p.y / 50.0) * (1.0 - ((p.x - 50.0) / 50.0).powi(2));
            Point::new(p.x, p.y + lift)
        };
        let out = bend(&pic, Affine::IDENTITY, 2, &arch).expect("bent");
        assert!((out.rect.y1 - 70.0).abs() < 1e-6, "{:?}", out.rect);
        // Above the old top in the middle: the picture, lifted.
        assert_eq!(at(&out, 40.0, 65.0), [255, 0, 0, 255]);
        assert_eq!(at(&out, 60.0, 65.0), [0, 0, 255, 255]);
        // Up at the ends nothing: the arch comes down there.
        assert_eq!(at(&out, 2.0, 68.0)[3], 0);
        assert_eq!(at(&out, 98.0, 68.0)[3], 0);
        // Low down the picture as it was.
        assert_eq!(at(&out, 10.0, 3.0), [255, 0, 0, 255]);
        assert_eq!(at(&out, 90.0, 3.0), [0, 0, 255, 255]);
    }

    /// For the quick picture of a drag a picture is bent at the density the
    /// screen shows, the same picture in the same place; the page's own,
    /// asked for after, has all its pixels.
    #[test]
    fn a_draft_bends_fewer_pixels_and_never_reaches_the_page() {
        let rect = Rect::new(0.0, 0.0, 80.0, 60.0);
        let pic = picture(800, 600, rect);
        let lean = |p: Point| Point::new(p.x + p.y * 0.2, p.y);
        let quick = with_draft(Some(2.0), || bend(&pic, Affine::IDENTITY, 5, &lean)).expect("bent");
        assert_eq!((quick.width_px, quick.height_px), (184, 120));
        let full = bend(&pic, Affine::IDENTITY, 5, &lean).expect("bent");
        assert_eq!((full.width_px, full.height_px), (920, 600));
        assert_eq!(quick.rect, full.rect);
        for (x, y) in [(10.0, 10.0), (30.0, 40.0), (60.0, 10.0), (75.0, 50.0)] {
            assert_eq!(at(&quick, x, y), at(&full, x, y), "{x},{y}");
        }
        // Finer than the picture itself: the picture as it is.
        let fine = with_draft(Some(50.0), || bend(&pic, Affine::IDENTITY, 6, &lean)).expect("bent");
        assert_eq!((fine.width_px, fine.height_px), (920, 600));
        assert!(draft().is_none());
        // Only the part seen, a little more round it, in its place; whole
        // for the page.
        let seen = Some(Rect::new(40.0, 0.0, 60.0, 20.0));
        let part = with_draft(Some(2.0), || {
            bend_seen(&pic, Affine::IDENTITY, 7, seen, &lean)
        })
        .expect("bent");
        assert_eq!(part.rect, Rect::new(39.0, 0.0, 61.0, 21.0));
        assert_eq!(at(&part, 50.0, 10.0), at(&full, 50.0, 10.0));
        let whole = bend_seen(&pic, Affine::IDENTITY, 7, seen, &lean).expect("bent");
        assert_eq!(whole.rect, full.rect);
    }

    /// Halved, a picture keeps its colours beside clear pixels (a clear
    /// one's colour does not bleed in), and an odd row or column counts.
    #[test]
    fn a_halved_picture_keeps_its_colours() {
        let red = [200, 0, 0, 255];
        let clear = [0, 255, 0, 0];
        let px: Vec<u8> = [red, clear, red, red, clear, red].concat();
        let (w, h, out) = halved(3, 2, &px);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out, [200, 0, 0, 128, 200, 0, 0, 255]);
    }

    #[test]
    fn a_large_picture_bent_in_bands_has_no_seams() {
        // Large enough to be drawn in bands of rows on several threads.
        let rect = Rect::new(0.0, 0.0, 800.0, 600.0);
        let pic = picture(800, 600, rect);
        let out = bend(&pic, Affine::IDENTITY, 3, &|p| p).expect("bent");
        let (w, h, px) = decode_rgba(&out.png).expect("decodes");
        assert_eq!((w, h), (800, 600));
        // Every pixel filled with its own colour, the rows where one band
        // meets the next included.
        for y in 0..h as usize {
            for x in [1usize, 200, 398, 401, 600, 798] {
                let o = (y * w as usize + x) * 4;
                let want = if x < 400 {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                };
                assert_eq!(px[o..o + 4], want, "pixel {x},{y}");
            }
        }
    }
}
