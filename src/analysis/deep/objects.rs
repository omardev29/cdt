use super::*;

pub(super) fn place<'a>(env: &'a mut HashMap<String, Val>, x: &Expr) -> Option<&'a mut Val> {
    match &x.kind {
        E::Load(name) => env.get_mut(name),
        E::Field(base, name) => {
            let Val::Object(_, fields) = place(env, base)? else {
                return None;
            };
            fields.get_mut(name)
        }
        _ => None,
    }
}
impl<'a> Engine<'a> {
    fn object(&mut self, id: usize, at: Position, depth: usize) -> Checked<Val> {
        if depth >= 24 {
            return Err(unsupported(at, "recursive class storage"));
        }
        self.tick(at)?;
        let c = self
            .classes
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| unsupported(at, "missing class layout"))?;
        let mut fields = HashMap::new();
        for (field, ty) in &c.fields {
            let value = match ty {
                Type::Class(inner) => self.object(*inner, at, depth + 1)?,
                _ => Val::Scalar(self.fresh_term(*ty, at)?),
            };
            fields.insert(field.clone(), value);
        }
        Ok(Val::Object(id, fields))
    }
    // A dynamic parameter may designate any concrete subclass. Check the
    // body separately under each combination, including null where legal.
    pub(super) fn roots(&mut self, f: &'a ir::Function) -> Checked<Vec<Path>> {
        let mut inputs = vec![self.inputs(f)?];
        for (idx, (_, ty)) in f.parameters.iter().enumerate() {
            let (id, dynamic, nullable) = match ty {
                Type::Class(k) => (*k, false, false),
                Type::ClassRef(k, d, n) => (*k, *d, *n),
                _ => continue,
            };
            let ids = if dynamic {
                self.classes
                    .iter()
                    .find(|c| c.id == id)
                    .ok_or_else(|| unsupported(f.position, "dynamic dispatch"))?
                    .concrete
                    .clone()
            } else {
                vec![id]
            };
            let mut cases = Vec::new();
            for v in inputs {
                for &k in &ids {
                    let mut row = v.clone();
                    row[idx] = self.object(k, f.position, 0)?;
                    cases.push(row);
                    if cases.len() > 128 {
                        return Err(unsupported(f.position, "dynamic receiver combinations"));
                    }
                }
                if nullable {
                    cases.push(v);
                }
            }
            if cases.is_empty() {
                return Err(unsupported(f.position, "empty receiver domain"));
            }
            inputs = cases;
        }
        let mut paths = Vec::new();
        for row in inputs {
            paths.extend(self.root_paths(Some(f), &f.body, row)?);
        }
        Ok(paths)
    }
}
