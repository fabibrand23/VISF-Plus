//! Small vector / quaternion maths (f32, Hamilton convention, x y z w).

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    pub fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
    pub fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    pub fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
    pub fn len(self) -> f32 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Quat {
    pub const IDENTITY: Quat = Quat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };
    pub const fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z + self.w * o.w
    }
    pub fn normalize(self) -> Self {
        let n = self.dot(self).sqrt();
        if n > 1e-12 { Self::new(self.x / n, self.y / n, self.z / n, self.w / n) } else { Self::IDENTITY }
    }
    pub fn conj(self) -> Self {
        Self::new(-self.x, -self.y, -self.z, self.w)
    }
    /// `self * o`: first `o`, then `self` (as rotations of vectors).
    pub fn mul(self, o: Self) -> Self {
        Self::new(
            self.w * o.x + self.x * o.w + self.y * o.z - self.z * o.y,
            self.w * o.y - self.x * o.z + self.y * o.w + self.z * o.x,
            self.w * o.z + self.x * o.y - self.y * o.x + self.z * o.w,
            self.w * o.w - self.x * o.x - self.y * o.y - self.z * o.z,
        )
    }
    pub fn rotate(self, v: Vec3) -> Vec3 {
        let p = Quat::new(v.x, v.y, v.z, 0.0);
        let r = self.mul(p).mul(self.conj());
        Vec3::new(r.x, r.y, r.z)
    }
    pub fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z, -self.w)
    }
    /// Angle (degrees) between two rotations (exact for small angles too).
    pub fn angle_to(self, o: Self) -> f32 {
        let r = self.conj().mul(o);
        let v = (r.x * r.x + r.y * r.y + r.z * r.z).sqrt();
        (2.0 * v.atan2(r.w.abs())).to_degrees()
    }
}
