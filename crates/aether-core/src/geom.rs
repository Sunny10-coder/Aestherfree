//! Geometry primitives shared by every surface.
//!
//! All layout is computed in device independent pixels (DIPs); the renderer scales
//! by the per-monitor DPI factor at draw time. Keeping the maths here means the
//! dock, notch, launcher and widgets cannot disagree about what a rectangle is.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn lerp(self, other: Point, t: f32) -> Point {
        let t = t.clamp(0.0, 1.0);
        Point::new(
            self.x + (other.x - self.x) * t,
            self.y + (other.y - self.y) * t,
        )
    }

    pub fn distance(self, other: Point) -> f32 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        (dx * dx + dy * dy).sqrt()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub w: f32,
    pub h: f32,
}

impl Size {
    pub const fn new(w: f32, h: f32) -> Self {
        Self { w, h }
    }

    pub fn is_empty(self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    pub fn lerp(self, other: Size, t: f32) -> Size {
        let t = t.clamp(0.0, 1.0);
        Size::new(
            self.w + (other.w - self.w) * t,
            self.h + (other.h - self.h) * t,
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn from_size(origin: Point, size: Size) -> Self {
        Self::new(origin.x, origin.y, size.w, size.h)
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn center(&self) -> Point {
        Point::new(self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    pub fn size(&self) -> Size {
        Size::new(self.w, self.h)
    }

    pub fn area(&self) -> f32 {
        self.w.max(0.0) * self.h.max(0.0)
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.y >= self.y && p.x <= self.right() && p.y <= self.bottom()
    }

    /// Inset on all sides by `by`, saturating at zero size instead of going negative.
    pub fn inset(&self, by: f32) -> Rect {
        Rect::new(
            self.x + by,
            self.y + by,
            (self.w - by * 2.0).max(0.0),
            (self.h - by * 2.0).max(0.0),
        )
    }

    pub fn inset_each(&self, left: f32, top: f32, right: f32, bottom: f32) -> Rect {
        Rect::new(
            self.x + left,
            self.y + top,
            (self.w - left - right).max(0.0),
            (self.h - top - bottom).max(0.0),
        )
    }

    pub fn intersect(&self, other: Rect) -> Option<Rect> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let r = self.right().min(other.right());
        let b = self.bottom().min(other.bottom());
        if r <= x || b <= y {
            None
        } else {
            Some(Rect::new(x, y, r - x, b - y))
        }
    }

    /// Fraction of `self` covered by `other`, in 0..=1.
    pub fn overlap_ratio(&self, other: Rect) -> f32 {
        if self.area() <= 0.0 {
            return 0.0;
        }
        self.intersect(other)
            .map(|r| r.area() / self.area())
            .unwrap_or(0.0)
    }

    pub fn union(&self, other: Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        let r = self.right().max(other.right());
        let b = self.bottom().max(other.bottom());
        Rect::new(x, y, r - x, b - y)
    }

    pub fn translate(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }

    /// Split into `n` equal columns with a gap between them. Used by the window
    /// manager's two/three/four column snap templates.
    pub fn split_columns(&self, n: usize, gap: f32) -> Vec<Rect> {
        if n == 0 {
            return Vec::new();
        }
        let total_gap = gap * (n.saturating_sub(1)) as f32;
        let col = ((self.w - total_gap) / n as f32).max(0.0);
        (0..n)
            .map(|i| Rect::new(self.x + i as f32 * (col + gap), self.y, col, self.h))
            .collect()
    }

    pub fn split_rows(&self, n: usize, gap: f32) -> Vec<Rect> {
        if n == 0 {
            return Vec::new();
        }
        let total_gap = gap * (n.saturating_sub(1)) as f32;
        let row = ((self.h - total_gap) / n as f32).max(0.0);
        (0..n)
            .map(|i| Rect::new(self.x, self.y + i as f32 * (row + gap), self.w, row))
            .collect()
    }

    /// Clamp the rectangle so it stays fully inside `bounds`.
    pub fn clamp_inside(&self, bounds: Rect) -> Rect {
        let w = self.w.min(bounds.w);
        let h = self.h.min(bounds.h);
        let x = self.x.clamp(bounds.x, (bounds.right() - w).max(bounds.x));
        let y = self.y.clamp(bounds.y, (bounds.bottom() - h).max(bounds.y));
        Rect::new(x, y, w, h)
    }
}

/// Four corner radii, in DIPs, for rounded adaptive geometry.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corners {
    pub tl: f32,
    pub tr: f32,
    pub br: f32,
    pub bl: f32,
}

impl Corners {
    pub const fn uniform(r: f32) -> Self {
        Self {
            tl: r,
            tr: r,
            br: r,
            bl: r,
        }
    }

    pub fn lerp(self, other: Corners, t: f32) -> Corners {
        let t = t.clamp(0.0, 1.0);
        let l = |a: f32, b: f32| a + (b - a) * t;
        Corners {
            tl: l(self.tl, other.tl),
            tr: l(self.tr, other.tr),
            br: l(self.br, other.br),
            bl: l(self.bl, other.bl),
        }
    }

    /// Clamp radii so they can never overlap within a rectangle of `size`.
    pub fn clamped(self, size: Size) -> Corners {
        let max = size.w.min(size.h) * 0.5;
        Corners {
            tl: self.tl.clamp(0.0, max),
            tr: self.tr.clamp(0.0, max),
            br: self.br.clamp(0.0, max),
            bl: self.bl.clamp(0.0, max),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_columns_accounts_for_gaps() {
        let r = Rect::new(0.0, 0.0, 1000.0, 500.0);
        let cols = r.split_columns(3, 10.0);
        assert_eq!(cols.len(), 3);
        assert!((cols[0].w - 326.666_7).abs() < 0.01);
        assert!((cols[2].right() - 1000.0).abs() < 0.01);
    }

    #[test]
    fn overlap_ratio_detects_full_and_partial_coverage() {
        let a = Rect::new(0.0, 0.0, 100.0, 100.0);
        assert!((a.overlap_ratio(Rect::new(0.0, 0.0, 100.0, 100.0)) - 1.0).abs() < 1e-6);
        assert!((a.overlap_ratio(Rect::new(50.0, 0.0, 100.0, 100.0)) - 0.5).abs() < 1e-6);
        assert_eq!(a.overlap_ratio(Rect::new(200.0, 200.0, 10.0, 10.0)), 0.0);
    }

    #[test]
    fn clamp_inside_keeps_rect_in_bounds() {
        let bounds = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        let r = Rect::new(1900.0, -40.0, 400.0, 300.0).clamp_inside(bounds);
        assert_eq!(r.right(), 1920.0);
        assert_eq!(r.y, 0.0);
        assert_eq!(r.w, 400.0);
    }

    #[test]
    fn corner_radii_are_clamped_to_half_of_shortest_side() {
        let c = Corners {
            tl: 999.0,
            tr: 8.0,
            br: 8.0,
            bl: 8.0,
        }
        .clamped(Size::new(100.0, 40.0));
        assert_eq!(c.tl, 20.0);
        assert_eq!(c.tr, 8.0);
    }
}
