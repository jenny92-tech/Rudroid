//! INPUT: synthetic receiver and list storage
//! OUTPUT: exact empty-list predicate tests
//! POS: regression coverage for the verified PlayMaker fast paths
use super::*;
#[test]
fn empty_requires_all_three_live_lists() {
    let plan = Plan {
        lists: [16, 24, 32],
        size: 16,
        skip: false,
        probe: true,
        class: 0,
        version: 20,
    };
    let mut lists = [[0usize; 3]; 3];
    let mut fsm = [std::ptr::null::<u8>(); 5];
    for (i, list) in lists.iter().enumerate() {
        fsm[i + 2] = list.as_ptr().cast();
    }
    let receiver = fsm.as_mut_ptr().cast();

    // SAFETY: the arrays supply aligned storage at all fixture offsets.
    let all_empty = |r, p: &Plan| unsafe { empty_versions(r, p).is_some() };
    assert!(!all_empty(std::ptr::null_mut(), &plan));
    assert!(all_empty(receiver, &plan));
    for i in 0..3 {
        lists[i][2] = 1;
        assert!(!all_empty(receiver, &plan));
        lists[i][2] = 0;
        let ptr = fsm[i + 2];
        fsm[i + 2] = std::ptr::null();
        assert!(!all_empty(receiver, &plan));
        fsm[i + 2] = ptr;
    }
    fsm[4] = fsm[3];
    assert!(!all_empty(receiver, &plan));
    fsm[4] = lists[2].as_ptr().cast();
    lists[0][0] = 1;
    assert!(!all_empty(receiver, &plan));
    std::hint::black_box((lists, fsm));
}

#[test]
fn pending_work_or_incomplete_state_arrays_always_fall_back() {
    let mut fsm = [0usize; 40];
    let mut array = [0usize; 6];
    let mut state = [0usize; 18];
    let scan = |f: &mut [usize; 40]| {
        // SAFETY: aligned synthetic fields, populated with live arrays below.
        unsafe { loop_count::clean_states(f.as_mut_ptr().cast()) }
    };
    assert_eq!(scan(&mut fsm), None);
    fsm[8] = array.as_mut_ptr() as usize;
    array[3] = 2;
    array[4] = state.as_mut_ptr() as usize;
    assert_eq!(scan(&mut fsm), None);
    array[5] = array[4];
    assert_eq!(scan(&mut fsm), Some(2));
    state[17] = 1;
    assert_eq!(scan(&mut fsm), None);
    state[17] = 0;
    for offset in [0xf8, 0x138] {
        fsm[offset / 8] = array[4];
        assert_eq!(scan(&mut fsm), None);
        fsm[offset / 8] = 0;
    }
    array[3] = usize::MAX;
    assert_eq!(scan(&mut fsm), None);
    std::hint::black_box((state, array));
}

#[test]
fn empty_list_versions_wrap_and_unexpected_effects_disable_bypass() {
    assert_eq!(
        version_delta([3, u32::MAX, u32::MAX], [3, 1, 0]),
        Some([0, 2, 1])
    );
    assert_eq!(version_delta([0; 3], [0, 1, 1]), Some([0, 1, 1]));
    for unexpected in [[1, 2, 1], [0, 0, 0], [0, 3, 1], [0, 2, 0]] {
        assert_eq!(version_delta([0; 3], unexpected), None);
    }
}
