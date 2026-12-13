use super::Range;

#[test]
fn progression_never_wraps_at_either_end() {
    let up = Range::new(i64::MAX - 2, i64::MAX, 3).unwrap();
    let down = Range::new(i64::MIN + 2, i64::MIN, -3).unwrap();
    assert_eq!(up.into_iter().collect::<Vec<_>>(), [i64::MAX - 2]);
    assert_eq!(down.into_iter().collect::<Vec<_>>(), [i64::MIN + 2]);
    assert_eq!(
        Range::new(i64::MAX, i64::MIN, i64::MIN).unwrap().get(-1),
        Some(-1)
    );
    let huge = Range::new(i64::MIN, i64::MAX, 1).unwrap();
    assert_eq!(huge.len(), u64::MAX);
    assert_eq!(huge.get(-1), Some(i64::MAX - 1));
    assert_eq!(huge.index(i64::MAX - 1), Some(u64::MAX - 1));
    assert!(!huge.contains(i64::MAX));
}

#[test]
fn small_progressions_agree_with_a_direct_reference() {
    for start in -9..=9 {
        for stop in -9..=9 {
            for step in (-5..=5).filter(|step| *step != 0) {
                let range = Range::new(start, stop, step).unwrap();
                let mut expected = Vec::new();
                let mut item = start;
                while if step > 0 { item < stop } else { item > stop } {
                    expected.push(item);
                    item += step;
                }
                assert_eq!(range.into_iter().collect::<Vec<_>>(), expected);
                assert_eq!(range.len() as usize, expected.len());
                for value in -10..=10 {
                    assert_eq!(range.contains(value), expected.contains(&value));
                    assert_eq!(
                        range.index(value),
                        expected.iter().position(|&i| i == value).map(|i| i as u64)
                    );
                }
                for (offset, item) in expected.iter().enumerate() {
                    assert_eq!(range.get(offset as i64), Some(*item));
                    assert_eq!(
                        range.get(offset as i64 - expected.len() as i64),
                        Some(*item)
                    );
                }
                assert_eq!(range.get(expected.len() as i64), None);
            }
        }
    }
    assert!(Range::new(0, 9, 0).is_none());
}

#[test]
fn normalizes_slice_indices_without_materializing_the_range() {
    let source = Range::new(0, 20, 2).unwrap();
    type SliceCase = (Option<i64>, Option<i64>, Option<i64>, &'static [i64]);
    let cases: &[SliceCase] = &[
        (None, None, None, &[0, 2, 4, 6, 8, 10, 12, 14, 16, 18]),
        (Some(1), Some(-2), Some(3), &[2, 8, 14]),
        (None, None, Some(-2), &[18, 14, 10, 6, 2]),
        (None, Some(-1), Some(-2), &[]),
        (Some(200), Some(-200), Some(-3), &[18, 12, 6, 0]),
        (Some(-200), Some(200), Some(3), &[0, 6, 12, 18]),
    ];
    for &(start, stop, step, expected) in cases {
        assert_eq!(
            source
                .slice(start, stop, step)
                .unwrap()
                .into_iter()
                .collect::<Vec<_>>(),
            expected
        );
    }
    let empty = Range::new(2, 0, 1).unwrap();
    assert!(empty.slice(None, None, Some(-1)).unwrap().is_empty());
    assert_eq!(
        source.slice(None, None, Some(0)),
        Err(super::SliceError::ZeroStep)
    );
    assert_eq!(
        source.slice(None, None, Some(i64::MAX)),
        Err(super::SliceError::Overflow)
    );
}
