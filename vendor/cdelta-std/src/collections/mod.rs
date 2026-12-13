use std::{borrow::Borrow, collections::HashMap, hash::Hash};

/// A hash index plus insertion-order slots. Removing entries preserves the
/// remaining order. Rebuilding after half the slots become empty amortizes
/// compaction over preceding deletions.
pub struct Dictionary<K, V> {
    index: HashMap<K, usize>,
    slots: Vec<Option<(K, V)>>,
}

impl<K: Eq + Hash + Clone, V> Dictionary<K, V> {
    pub fn new() -> Self {
        Self {
            index: HashMap::new(),
            slots: Vec::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    pub fn len(&self) -> usize {
        self.index.len()
    }

    pub fn get<Q: Eq + Hash + ?Sized>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        self.index
            .get(key)
            .and_then(|&index| self.slots[index].as_ref().map(|(_, value)| value))
    }

    pub fn get_mut<Q: Eq + Hash + ?Sized>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
    {
        let slot = *self.index.get(key)?;
        self.slots[slot].as_mut().map(|(_, value)| value)
    }

    pub fn contains<Q: Eq + Hash + ?Sized>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.index.contains_key(key)
    }

    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        use std::collections::hash_map::Entry;
        match self.index.entry(key) {
            Entry::Occupied(entry) => {
                let (_, old) = self.slots[*entry.get()].as_mut().expect("live slot");
                Some(std::mem::replace(old, value))
            }
            Entry::Vacant(entry) => {
                self.slots.push(Some((entry.key().clone(), value)));
                entry.insert(self.slots.len() - 1);
                None
            }
        }
    }

    pub fn remove<Q: Eq + Hash + ?Sized>(&mut self, key: &Q) -> Option<V>
    where
        K: Borrow<Q>,
    {
        let slot = self.index.remove(key)?;
        let (_, value) = self.slots[slot].take().expect("live slot");
        if self.index.len() <= self.slots.len() / 2 {
            self.slots.retain(Option::is_some);
            for (index, pair) in self.slots.iter().enumerate() {
                let (key, _) = pair.as_ref().expect("compacted slot");
                *self.index.get_mut::<K>(key).expect("indexed slot") = index;
            }
        }
        Some(value)
    }

    pub fn items(&self) -> impl Iterator<Item = (&K, &V)> {
        self.slots.iter().flatten().map(|(key, value)| (key, value))
    }

    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.slots
            .iter()
            .filter_map(|pair| pair.as_ref().map(|(key, _)| key))
    }

    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.slots
            .iter()
            .filter_map(|pair| pair.as_ref().map(|(_, value)| value))
    }
}

impl<K: Eq + Hash + Clone, V: PartialEq> PartialEq for Dictionary<K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len()
            && self
                .slots
                .iter()
                .flatten()
                .all(|(key, value)| other.get(key) == Some(value))
    }
}

impl<K: Eq + Hash + Clone, V> Default for Dictionary<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::Dictionary;

    #[test]
    fn keeps_order_across_replacement_compaction_and_reinsertion() {
        let mut dictionary = Dictionary::new();
        for n in 0..20 {
            dictionary.insert(n, n * 2);
        }
        assert_eq!(dictionary.insert(15, -1), Some(30));
        for n in 0..15 {
            assert_eq!(dictionary.remove(&n), Some(n * 2));
        }
        dictionary.insert(1, 200);
        assert_eq!(
            dictionary.keys().copied().collect::<Vec<_>>(),
            [15, 16, 17, 18, 19, 1]
        );
        assert_eq!(dictionary.get(&15), Some(&-1));
        assert_eq!(dictionary.get(&14), None);
    }

    #[test]
    fn compares_by_entries_and_queries_owned_text_by_borrow() {
        let mut a = Dictionary::new();
        let mut b = Dictionary::new();
        a.insert(String::from("a"), 1);
        a.insert(String::from("b"), 2);
        b.insert(String::from("b"), 2);
        b.insert(String::from("a"), 1);
        assert!(a == b);
        assert_eq!(a.remove("a"), Some(1));
        assert!(!a.contains("a"));
        assert_eq!(a.get("b"), Some(&2));
    }
}
