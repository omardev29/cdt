//! Ordered writes represent integer/Boolean keys without assuming that
//! syntactically different expressions denote distinct cells.
use super::*;
impl Engine<'_> {
    pub(super) fn lookup(
        &mut self,
        p: &mut Path,
        at: Position,
        rows: &[(Term, Term)],
        k: &Term,
    ) -> Checked<Term> {
        let mut present = "false".to_string();
        let mut value = rows
            .first()
            .map(|r| r.1.clone())
            .unwrap_or_else(|| Term::int(0));
        for (key, v) in rows {
            let eq = format!("(= {} {})", k.code, key.code);
            present = format!("(or {present} {eq})");
            value = memory::select(&eq, v, &value);
        }
        self.require(p, at, present, false, "missing dictionary key")?;
        Ok(value)
    }
    pub(super) fn distinct_count(&mut self, rows: &[(Term, Term)]) -> Term {
        let mut count = "0".to_string();
        for (i, (k, _)) in rows.iter().enumerate() {
            let mut fresh = "true".to_string();
            for (prev, _) in &rows[..i] {
                fresh = format!("(and {fresh} (distinct {} {}))", prev.code, k.code);
            }
            count = format!("(+ {count} (ite {fresh} 1 0))");
        }
        Term::raw(count, 0, rows.len() as i128)
    }
}
