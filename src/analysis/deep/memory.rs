use super::*;
use ir::CollectionOp as C;
pub(super) fn select(c: &str, a: &Term, b: &Term) -> Term {
    let code = format!("(ite {c} {} {})", a.code, b.code);
    if a.width != 0 {
        Term::fp(code, a.width)
    } else if a.boolean {
        Term::bool(
            code,
            if a.truth() == b.truth() {
                a.truth()
            } else {
                None
            },
        )
    } else {
        Term::raw(code, a.lo.min(b.lo), a.hi.max(b.hi))
    }
}
impl Engine<'_> {
    fn key_value(&self, at: Position, t: Term) -> Checked<values::Key> {
        if t.boolean {
            t.truth().map(values::Key::Bool)
        } else {
            t.known().map(values::Key::Int)
        }
        .ok_or_else(|| unsupported(at, "symbolic dictionary keys"))
    }
    pub(super) fn key(&mut self, p: &mut Path, x: &Expr) -> Checked<values::Key> {
        match &x.kind {
            E::Literal(Literal::Text(v)) => Ok(values::Key::Text(v.clone())),
            E::OwnText(v) | E::TextView(v) => self.key(p, v),
            _ => {
                let t = self.scalar(p, x)?;
                self.key_value(x.position, t)
            }
        }
    }
    pub(super) fn index(
        &mut self,
        p: &mut Path,
        at: Position,
        items: &[Term],
        k: &Term,
    ) -> Checked<Term> {
        let len = items.len() as i128;
        self.require(
            p,
            at,
            inside(&k.code, 0, len - 1),
            len == 0 || k.hi < 0 || k.lo >= len,
            "array index out of bounds",
        )?;
        if let Some(i) = k
            .known()
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| items.get(i))
        {
            return Ok(i.clone());
        }
        let mut result = items.first().cloned().unwrap_or_else(|| Term::int(0));
        for (i, item) in items.iter().enumerate().skip(1) {
            result = select(&format!("(= {} {i})", k.code), item, &result);
        }
        Ok(result)
    }
    pub(super) fn store(
        &mut self,
        p: &mut Path,
        owner: &Expr,
        index: &Expr,
        value: &Expr,
        previous: &Option<String>,
    ) -> Checked<()> {
        let at = index.position;
        let E::Load(name) = &owner.kind else {
            return Err(unsupported(at, "aliased array writes"));
        };
        if let Some(Val::Table(mut rows)) = p.env.get(name).cloned() {
            if rows.len() >= 64 {
                return Err(unsupported(at, "symbolic dictionary write budget"));
            }
            let key = self.scalar(p, index)?;
            if let Some(sym) = previous {
                let old = self.lookup(p, at, &rows, &key)?;
                p.env.insert(sym.clone(), Val::Scalar(old));
            }
            rows.push((key, self.scalar(p, value)?));
            p.env.insert(name.clone(), Val::Table(rows));
            return Ok(());
        }
        if let Some(Val::Dict(mut table)) = p.env.get(name).cloned() {
            let key = self.key(p, index)?;
            if let Some(sym) = previous {
                self.require(
                    p,
                    at,
                    table.contains_key(&key).to_string(),
                    !table.contains_key(&key),
                    "missing dictionary key",
                )?;
                p.env.insert(
                    sym.clone(),
                    Val::Scalar(table.get(&key).cloned().unwrap_or_else(|| Term::int(0))),
                );
            }
            table.insert(key, self.scalar(p, value)?);
            p.env.insert(name.clone(), Val::Dict(table));
            return Ok(());
        }
        let k = self.scalar(p, index)?;
        let Some(Val::Array(mut items)) = p.env.get(name).cloned() else {
            return Err(unsupported(at, "non-array store"));
        };
        let old = self.index(p, at, &items, &k)?;
        if let Some(sym) = previous {
            p.env.insert(sym.clone(), Val::Scalar(old));
        }
        let v = self.scalar(p, value)?;
        for (i, el) in items.iter_mut().enumerate() {
            if k.known() == Some(i as i128) {
                *el = v.clone();
            } else if k.known().is_none() {
                *el = select(&format!("(= {} {i})", k.code), &v, el);
                self.validate(p, el, at)?;
            }
        }
        p.env.insert(name.clone(), Val::Array(items));
        Ok(())
    }
    pub(super) fn mutate(
        &mut self,
        p: &mut Path,
        base: &Expr,
        op: C,
        args: &[Expr],
    ) -> Checked<Val> {
        let at = base.position;
        let E::Load(name) = &base.kind else {
            return Err(unsupported(at, "aliased memory"));
        };
        match op {
            C::Push => {
                let value = self.scalar(p, &args[0])?;
                if let Some(Val::Array(items)) = p.env.get_mut(name)
                    && items.len() < 256
                {
                    items.push(value);
                    return Ok(Val::Unit);
                }
            }
            C::Pop => {
                if let Some(Val::Array(items)) = p.env.get_mut(name) {
                    items.pop();
                    return Ok(Val::Unit);
                }
            }
            _ => {}
        }
        Err(unsupported(at, "this collection operation or memory bound"))
    }
}
