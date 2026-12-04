//! View letterbox and normalized coordinate mapping.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LetterboxRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Compute letterboxed content rect inside a view for a given video aspect.
pub fn content_letterbox(
    view_w: f64,
    view_h: f64,
    video_w: f64,
    video_h: f64,
) -> Option<LetterboxRect> {
    if view_w <= 0.0 || view_h <= 0.0 || video_w <= 0.0 || video_h <= 0.0 {
        return None;
    }
    let scale = (view_w / video_w).min(view_h / video_h);
    let w = video_w * scale;
    let h = video_h * scale;
    Some(LetterboxRect {
        x: (view_w - w) * 0.5,
        y: (view_h - h) * 0.5,
        w,
        h,
    })
}

/// Map pointer in view coordinates to normalized content coords. `None` if in letterbox.
pub fn map_pointer_to_norm(
    view_x: f64,
    view_y: f64,
    view_w: f64,
    view_h: f64,
    video_w: f64,
    video_h: f64,
) -> Option<(f64, f64)> {
    let box_ = content_letterbox(view_w, view_h, video_w, video_h)?;
    if view_x < box_.x || view_y < box_.y || view_x > box_.x + box_.w || view_y > box_.y + box_.h {
        return None;
    }
    let nx = (view_x - box_.x) / box_.w;
    let ny = (view_y - box_.y) / box_.h;
    Some(clamp_norm(nx, ny))
}

/// Clamp normalized coordinates into `[0.0, 1.0]`.
pub fn clamp_norm(x: f64, y: f64) -> (f64, f64) {
    (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))
}

/// Map normalized coords to integer screen pixels on the agent.
pub fn norm_to_pixel(nx: f64, ny: f64, screen_w: u32, screen_h: u32) -> (i32, i32) {
    let (nx, ny) = clamp_norm(nx, ny);
    let x = (nx * f64::from(screen_w.saturating_sub(1))).round() as i32;
    let y = (ny * f64::from(screen_h.saturating_sub(1))).round() as i32;
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_norm_works() {
        assert_eq!(clamp_norm(-1.0, 2.0), (0.0, 1.0));
        assert_eq!(clamp_norm(0.3, 0.7), (0.3, 0.7));
    }

    #[test]
    fn letterbox_center_maps_to_half() {
        // 16:9 video in square view → horizontal bars? 800x450 in 800x800 → bars top/bottom
        let n = map_pointer_to_norm(400.0, 400.0, 800.0, 800.0, 1600.0, 900.0).unwrap();
        assert!((n.0 - 0.5).abs() < 1e-9);
        assert!((n.1 - 0.5).abs() < 1e-9);
    }

    #[test]
    fn letterbox_outside_is_none() {
        assert!(map_pointer_to_norm(10.0, 10.0, 800.0, 800.0, 1600.0, 900.0).is_none());
    }

    #[test]
    fn norm_to_pixel_corners() {
        assert_eq!(norm_to_pixel(0.0, 0.0, 1920, 1080), (0, 0));
        assert_eq!(norm_to_pixel(1.0, 1.0, 1920, 1080), (1919, 1079));
    }
}
