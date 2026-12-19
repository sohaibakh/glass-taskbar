//! Integer screen rectangles.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IRect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl IRect {
    pub const fn new(l: i32, t: i32, r: i32, b: i32) -> Self {
        IRect { l, t, r, b }
    }
    pub fn w(&self) -> i32 {
        self.r - self.l
    }
    pub fn h(&self) -> i32 {
        self.b - self.t
    }
    pub fn is_empty(&self) -> bool {
        self.w() <= 0 || self.h() <= 0
    }
    pub fn cx(&self) -> i32 {
        (self.l + self.r) / 2
    }
    pub fn union(&self, o: &IRect) -> IRect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        IRect::new(self.l.min(o.l), self.t.min(o.t), self.r.max(o.r), self.b.max(o.b))
    }
    pub fn intersect(&self, o: &IRect) -> IRect {
        let r = IRect::new(self.l.max(o.l), self.t.max(o.t), self.r.min(o.r), self.b.min(o.b));
        if r.is_empty() {
            IRect::default()
        } else {
            r
        }
    }
    pub fn contains(&self, o: &IRect) -> bool {
        o.l >= self.l && o.t >= self.t && o.r <= self.r && o.b <= self.b
    }
    pub fn offset(&self, dx: i32, dy: i32) -> IRect {
        IRect::new(self.l + dx, self.t + dy, self.r + dx, self.b + dy)
    }
    pub fn inflate(&self, dx: i32, dy: i32) -> IRect {
        IRect::new(self.l - dx, self.t - dy, self.r + dx, self.b + dy)
    }
}
