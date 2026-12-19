//! Shared by Rudroid and Launcher Pack LOVE-lite. Sync with soft_keyboard.lua.
//! SDL left/right sticks or Android X/Y/Z/RZ, normalized to [-1, 1].
#![forbid(unsafe_code)]
pub const DELAY_MS: u64 = 165;
pub const INTERVAL_MS: u64 = 48;

/// Select one cardinal direction. A diagonal must clearly cross the
/// previous axis before switching, even when SDL reports X and Y separately.
pub fn direction(axes: [f32; 4], previous: Option<usize>) -> Option<usize> {
    let [x, y, z, rz] = axes;
    let strength = [(-x).max(-z), x.max(z), (-y).max(-rz), y.max(rz)];
    let mut best = 0;
    for i in 1..4 {
        if strength[i] > strength[best] {
            best = i;
        }
    }
    if let Some(old) = previous {
        if strength[old] > 0.28 && strength[old] + 0.16 >= strength[best] {
            return Some(old);
        }
    }
    (strength[best] >= 0.50).then_some(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dead_zone_diagonal_and_reverse() {
        assert_eq!(direction([0.24, 0., 0., 0.], None), None);
        assert_eq!(direction([0., 0., -0.8, 0.], None), Some(0));
        assert_eq!(direction([-0.7, 0.8, 0., 0.], Some(0)), Some(0));
        assert_eq!(direction([-0.4, 0.9, 0., 0.], Some(0)), Some(3));
        assert_eq!(direction([0., -0.9, 0., 0.], Some(3)), Some(2));
        assert_eq!(direction([0., 0.1, 0., 0.], Some(2)), None);
    }
}
