//! View models: everything templates need, computed and formatted up front.

/// A circular progress ring (SVG, radius 26).
#[derive(Debug, Clone, PartialEq)]
pub struct Ring {
    pub label: String,
    pub done: usize,
    pub total: usize,
    pub dash: f64,
    pub circumference: f64,
}

impl Ring {
    pub const RADIUS: f64 = 26.0;

    pub fn new(label: impl Into<String>, done: usize, total: usize) -> Ring {
        let circumference = 2.0 * std::f64::consts::PI * Self::RADIUS;
        let dash = if total == 0 { 0.0 } else { circumference * done.min(total) as f64 / total as f64 };
        Ring { label: label.into(), done, total, dash, circumference }
    }

    pub fn complete(&self) -> bool {
        self.total > 0 && self.done >= self.total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_geometry() {
        let r = Ring::new("Bills", 2, 4);
        assert!((r.circumference - 163.363).abs() < 0.01, "{}", r.circumference);
        assert!((r.dash - 81.681).abs() < 0.01, "{}", r.dash);
        assert_eq!(Ring::new("x", 0, 0).dash, 0.0);
        assert_eq!(Ring::new("x", 3, 3).dash, Ring::new("x", 3, 3).circumference);
    }
}
