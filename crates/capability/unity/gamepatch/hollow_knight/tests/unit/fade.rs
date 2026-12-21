//! INPUT: synthetic owner, texture and color changes
//! OUTPUT: exact duplicate and exception-path regression tests
//! POS: CameraFade cache invariants
use super::*;
#[test]
fn only_completed_matching_uploads_are_reusable() {
    let c = Color(0., 0., 0., 0.);
    let mut a = Cache {
        last: None,
        calls: 0,
        repeated: 0,
    };
    assert!(!a.begin(1, 2, c));
    assert!(!a.begin(1, 2, c));
    for (owner, texture, color) in [
        (2, 2, c),
        (1, 3, c),
        (1, 0, c),
        (1, 2, Color(0., 0., 0., 0.001)),
        (1, 2, Color(0., 0., 0., f32::NAN)),
    ] {
        a.last = Some((1, 2, c));
        assert!(!a.begin(owner, texture, color));
    }
    a.last = Some((1, 2, c));
    assert!(a.begin(1, 2, Color(-0., 0., 0., 0.)));
    assert_eq!(a.repeated, 1);
}
