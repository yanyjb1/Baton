// The type lattice for static checking: a small structural Ty with join (unification of branches).
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ty {
    Unknown,
    Null,
    Int,
    Float,
    Bool,
    Str,
    List(Box<Ty>),
    Dict(Box<Ty>),
    Record(BTreeMap<String, Ty>),
    Graph,
    Union(Vec<Ty>),
}

impl Ty {
    pub fn nullable(t: Ty) -> Ty {
        Self::join(t, Ty::Null)
    }

    pub fn join(a: Ty, b: Ty) -> Ty {
        if a == b {
            return a;
        }
        if matches!(a, Ty::Unknown) || matches!(b, Ty::Unknown) {
            return Ty::Unknown;
        }
        let mut parts = Vec::new();
        push_flat(&mut parts, a);
        push_flat(&mut parts, b);
        // Widen (Int, Float) into Float so numeric branches stay crisp.
        if parts.contains(&Ty::Int) && parts.contains(&Ty::Float) {
            parts.retain(|t| *t != Ty::Int);
        }
        // Merge compatible lists/dicts element-wise.
        let mut lists = Vec::new();
        let mut non_lists = Vec::new();
        for p in parts {
            match p {
                Ty::List(inner) => lists.push(*inner),
                other => non_lists.push(other),
            }
        }
        if !lists.is_empty() {
            let mut elem = lists.remove(0);
            for next in lists {
                elem = Ty::join(elem, next);
            }
            non_lists.push(Ty::List(Box::new(elem)));
        }
        if non_lists.len() == 1 {
            non_lists.pop().unwrap()
        } else {
            non_lists.sort_by_key(|t| t.display());
            non_lists.dedup();
            Ty::Union(non_lists)
        }
    }

    pub fn non_null(&self) -> Ty {
        match self {
            Ty::Union(parts) => {
                let kept: Vec<Ty> = parts.iter().filter(|t| **t != Ty::Null).cloned().collect();
                match kept.len() {
                    0 => Ty::Null,
                    1 => kept.into_iter().next().unwrap(),
                    _ => Ty::Union(kept),
                }
            }
            other => other.clone(),
        }
    }

    pub fn is_nullable(&self) -> bool {
        match self {
            Ty::Null => true,
            Ty::Union(parts) => parts.iter().any(|t| *t == Ty::Null),
            _ => false,
        }
    }

    pub fn is_numeric_exact(&self) -> bool {
        matches!(self, Ty::Int | Ty::Float)
    }

    pub fn display(&self) -> String {
        match self {
            Ty::Unknown => "any".to_string(),
            Ty::Null => "null".to_string(),
            Ty::Int => "int".to_string(),
            Ty::Float => "float".to_string(),
            Ty::Bool => "bool".to_string(),
            Ty::Str => "str".to_string(),
            Ty::List(inner) => format!("list[{}]", inner.display()),
            Ty::Dict(val) => format!("dict[{}]", val.display()),
            Ty::Record(fields) => {
                let parts: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| format!("{k}: {}", v.display()))
                    .collect();
                format!("record{{{}}}", parts.join(", "))
            }
            Ty::Graph => "graph".to_string(),
            Ty::Union(parts) => parts
                .iter()
                .map(Ty::display)
                .collect::<Vec<_>>()
                .join(" | "),
        }
    }
}

fn push_flat(out: &mut Vec<Ty>, t: Ty) {
    match t {
        Ty::Union(items) => {
            for i in items {
                push_flat(out, i);
            }
        }
        other => {
            if !out.contains(&other) {
                out.push(other);
            }
        }
    }
}
