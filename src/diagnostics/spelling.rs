pub fn closest<'a>(name: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let mut best = None;
    let mut tied = false;
    let threshold = match name.len() {
        0..=2 => return None,
        3..=4 => 1,
        _ => 2,
    };
    for candidate in candidates {
        if candidate.len().abs_diff(name.len()) > threshold {
            continue;
        }
        let score = distance(name.as_bytes(), candidate.as_bytes());
        if score == 0 || score > threshold {
            continue;
        }
        match best {
            Some((lower, _)) if lower < score => {}
            Some((same, other)) if same == score => tied |= candidate != other,
            _ => {
                best = Some((score, candidate));
                tied = false;
            }
        }
    }
    best.filter(|_| !tied).map(|(_, candidate)| candidate)
}

fn distance(left: &[u8], right: &[u8]) -> usize {
    // Limit diagnostics work for pathological identifiers.
    if left.len() > 128 || right.len() > 128 {
        return usize::MAX;
    }
    let mut older = vec![0; right.len() + 1];
    let mut previous: Vec<_> = (0..=right.len()).collect();
    let mut current = vec![0; right.len() + 1];
    for (i, &a) in left.iter().enumerate() {
        current[0] = i + 1;
        for (j, &b) in right.iter().enumerate() {
            let cost = usize::from(a != b);
            current[j + 1] = (previous[j + 1] + 1)
                .min(current[j] + 1)
                .min(previous[j] + cost);
            if i > 0 && j > 0 && a == right[j - 1] && left[i - 1] == b {
                current[j + 1] = current[j + 1].min(older[j - 1] + 1);
            }
        }
        std::mem::swap(&mut older, &mut previous);
        std::mem::swap(&mut previous, &mut current);
    }
    previous[right.len()]
}

#[cfg(test)]
mod tests {
    use super::closest;

    #[test]
    fn only_a_unique_close_match_is_suggested() {
        assert_eq!(closest("pritnln", ["print", "println"]), Some("println"));
        assert_eq!(closest("vra", ["var"]), Some("var"));
        assert_eq!(closest("rang", ["range", "range"]), Some("range"));
        assert_eq!(closest("cost", ["cast", "most"]), None);
        assert_eq!(closest("something", ["while"]), None);
    }
}
