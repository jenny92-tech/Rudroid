use super::crossover;
#[test]
fn crossover_balances_order_and_returns_to_original() {
    assert!(!crossover(4));
    let expected = [false, true, true, false, true, false, false, true];
    for (i, skip) in expected.into_iter().enumerate() {
        for second in 0..4 {
            assert_eq!(crossover(5 + i as u64 * 4 + second), skip);
        }
    }
    assert!(!crossover(37));
}
