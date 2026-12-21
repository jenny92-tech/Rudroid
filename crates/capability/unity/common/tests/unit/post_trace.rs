//! INPUT: nested camera and display scopes
//! OUTPUT: scope restoration and sampling assertions
//! POS: keeps secondary presentation separate from its parent
use super::*;
#[test]
fn nested_display_returns_to_parent() {
    let p = std::ptr::null_mut();
    let counts = Cell::new([0; 4]);
    {
        let _brightness = enter(&counts, 2, p, p);
        {
            let _display = enter(&counts, 3, p, p);
            assert_eq!(SCOPE.get().stage, 3);
            {
                let _delegate = suppress();
                assert!(!SCOPE.get().sample);
            }
            assert_eq!(SCOPE.get().stage, 3);
            assert!(SCOPE.get().sample);
        }
        assert_eq!(SCOPE.get().stage, 2);
    }
    assert!(!SCOPE.get().sample);
    for i in 1usize..=9 {
        let _bloom = enter(&counts, 0, p, p);
        assert_eq!(SCOPE.get().sample, i <= 3 || i.is_power_of_two());
    }
}

#[test]
fn unknown_stage_masks_parent_without_incrementing() {
    let counts = Cell::new([0]);
    let p = std::ptr::null_mut();
    let _outer = enter(&counts, 0, p, p);
    {
        let _unknown = enter(&counts, 1, p, p);
        assert_eq!(count(), 0);
        assert!(!SCOPE.get().sample);
    }
    assert_eq!(count(), 1);
    assert_eq!(counts.get(), [1]);
}
