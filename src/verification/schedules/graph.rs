use std::collections::{BTreeSet, HashSet};

#[derive(Default, Debug)]
pub(super) struct Graph(pub Vec<(u64, String)>);

impl Graph {
    pub fn push(&mut self, clock: &mut u64, event: String) -> Result<(), String> {
        if self.0.len() >= 64 {
            return Err("schedule limit of 64 writes exceeded".into());
        }
        let bit = 1u64 << self.0.len();
        self.0.push((*clock, event));
        *clock |= bit;
        Ok(())
    }
    fn enabled(&self, done: u64) -> impl Iterator<Item = (u64, &str)> {
        self.0
            .iter()
            .enumerate()
            .filter_map(move |(i, (deps, label))| {
                let bit = 1u64 << i;
                (done & bit == 0 && deps & !done == 0).then_some((done | bit, label.as_str()))
            })
    }

    // Explore the product of a candidate down-set and ALL source
    // down-sets matching the same observable prefix. Greedy matching
    // is unsound when two workers print the same value.
    pub fn includes(&self, candidate: &Graph) -> Result<usize, String> {
        if self.0.len() != candidate.0.len() {
            return Err("changed number of observable writes".into());
        }
        let mut todo = vec![(0u64, vec![0u64])];
        let mut seen = HashSet::new();
        let mut budget = 1_000_000usize;
        while let Some((done, states)) = todo.pop() {
            if !seen.insert((done, states.clone())) {
                continue;
            }
            for (next, label) in candidate.enabled(done) {
                let mut possible = BTreeSet::new();
                for &s in &states {
                    budget = budget
                        .checked_sub(self.0.len())
                        .ok_or("interleaving search budget exceeded")?;
                    for (n, event) in self.enabled(s) {
                        if event == label {
                            possible.insert(n);
                        }
                    }
                }
                if possible.is_empty() {
                    return Err(format!(
                        "disallowed interleaving at write {label:?} after {} events",
                        done.count_ones()
                    ));
                }
                todo.push((next, possible.into_iter().collect()));
            }
        }
        Ok(seen.len())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn graph(items: &[(u64, &str)]) -> Graph {
        Graph(items.iter().map(|(d, s)| (*d, s.to_string())).collect())
    }
    #[test]
    fn refinement_allows_serialization_but_not_removed_dependencies() {
        let parallel = graph(&[(0, "a"), (0, "b"), (3, "joined")]);
        let serial = graph(&[(0, "b"), (1, "a"), (3, "joined")]);
        assert_eq!(parallel.includes(&parallel), Ok(5));
        assert!(parallel.includes(&serial).is_ok());
        assert!(serial.includes(&parallel).is_err());
        assert!(
            parallel
                .includes(&graph(&[(0, "a"), (0, "b"), (1, "joined")]))
                .is_err()
        );
        assert!(parallel.includes(&graph(&[(0, "a"), (0, "b")])).is_err());
    }
    #[test]
    fn identical_writes_do_not_commit_to_a_worker() {
        let g = graph(&[(0, "x"), (0, "x"), (2, "y"), (1, "z")]);
        assert!(
            g.includes(&graph(&[(0, "x"), (1, "y"), (3, "x"), (7, "z")]))
                .is_ok()
        );
        assert!(
            g.includes(&graph(&[(0, "x"), (1, "y"), (3, "z"), (7, "x")]))
                .is_err()
        );
        let g = graph(&[(0, "x"); 20]);
        assert!(g.includes(&g).unwrap_err().contains("budget"));
    }
}
