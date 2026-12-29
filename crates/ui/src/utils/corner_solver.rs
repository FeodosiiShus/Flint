use gpui::Pixels;

/// Calculates the child’s content-corner radius for a single nested level.
///
/// child_content_radius = max(0, parent_radius - parent_border - parent_padding + self_border)
///
/// - parent_radius: outer corner radius of the parent element
/// - parent_border: border width of the parent element
/// - parent_padding: padding of the parent element
/// - self_border: border width of this child element (for content inset)
pub fn inner_corner_radius(
    parent_radius: Pixels,
    parent_border: Pixels,
    parent_padding: Pixels,
    self_border: Pixels,
) -> Pixels {
    (parent_radius - parent_border - parent_padding + self_border).max(Pixels::ZERO)
}

/// Solver for arbitrarily deep nested corner radii.
///
/// Each nested level’s outer border-box radius is:
///   R₀ = max(0, root_radius - root_border - root_padding)
///   Rᵢ = max(0, Rᵢ₋₁ - childᵢ₋₁_border - childᵢ₋₁_padding) for i > 0
pub struct CornerSolver {
    root_radius: Pixels,
    root_border: Pixels,
    root_padding: Pixels,
    children: Vec<(Pixels, Pixels)>, // (border, padding)
}

impl CornerSolver {
    pub fn new(root_radius: Pixels, root_border: Pixels, root_padding: Pixels) -> Self {
        Self {
            root_radius,
            root_border,
            root_padding,
            children: Vec::new(),
        }
    }

    pub fn add_child(mut self, border: Pixels, padding: Pixels) -> Self {
        self.children.push((border, padding));
        self
    }

    pub fn corner_radius(&self, level: usize) -> Pixels {
        if level == 0 {
            return (self.root_radius - self.root_border - self.root_padding).max(Pixels::ZERO);
        }
        if level > self.children.len() {
            return Pixels::ZERO;
        }
        let mut r = (self.root_radius - self.root_border - self.root_padding).max(Pixels::ZERO);
        for i in 0..level {
            let (b, p) = self.children[i];
            r = (r - b - p).max(Pixels::ZERO);
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use gpui::px;

    #[test]
    fn inner_corner_radius_subtracts_the_parent_inset_and_never_goes_negative() {
        for (radius, border, padding, self_border, expected) in [
            (16., 1., 4., 0., 11.),
            (16., 1., 4., 2., 13.),
            (8., 1., 10., 0., 0.),
            (12., 0., 12., 3., 3.),
        ] {
            assert_eq!(
                inner_corner_radius(px(radius), px(border), px(padding), px(self_border)),
                px(expected),
                "{radius} {border} {padding} {self_border}"
            );
        }
    }

    #[test]
    fn each_nesting_level_loses_the_insets_of_the_levels_above() {
        let solver = CornerSolver::new(px(24.), px(1.), px(3.))
            .add_child(px(2.), px(4.))
            .add_child(px(10.), px(10.))
            .add_child(px(0.), px(0.));
        for (level, expected) in [(0, 20.), (1, 14.), (2, 0.), (3, 0.), (4, 0.)] {
            assert_eq!(solver.corner_radius(level), px(expected), "level {level}");
        }
        let exhausted = CornerSolver::new(px(4.), px(2.), px(4.));
        assert_eq!(exhausted.corner_radius(0), px(0.));
    }
}
