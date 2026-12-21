use super::*;
#[test]
fn only_two_iterations_are_reduced_and_the_change_is_scoped() {
    for mut n in [0, 1, 2, 3] {
        let before = n;
        {
            // SAFETY: stack field lives through guard drop.
            let guard = unsafe { reduce(&mut n) };
            assert_eq!(guard.is_some(), before == 2);
            assert_eq!(n, if before == 2 { 1 } else { before });
        }
        assert_eq!(n, before);
    }
}
