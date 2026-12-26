// Unified Path AST (`a.b[expr].c`) shared by expressions, steps, type checking, runtime, and formatting.
use crate::score::syntax::expr::{parse_expr, Expr};
use crate::score::syntax::lexicon::{kw_name, namespace_root, Style, NAMESPACES};

// Canonical namespace root of a path, normalized across zh/en/score dialects at parse time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Root {
    Role,
    SelfRef,
    Roles,
    Round,
    Object,
    Relation,
    Param,
    Local(String),
}

// One path segment after the root: a literal key or a parsed dynamic bracket expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Seg {
    Lit(String),
    Dyn(Box<Expr>),
}

// Parsed path with normalized namespace root and typed segments.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    pub root: Root,
    pub segs: Vec<Seg>,
}

// A top-level field of one static section map, with the concrete role name for `roles.<r>.<f>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldRef<'a> {
    pub section: &'static str,
    pub field: &'a str,
    pub role: Option<&'a str>,
}

impl Path {
    // Parse a path string like `roles[人].精力` or `orch.matrix.seed` into a normalized `Path`.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err("路径不能为空".to_string());
        }
        let parts = split_raw(raw)?;
        let Some((first_is_dyn, first)) = parts.first() else {
            return Err("路径不能为空".to_string());
        };
        if *first_is_dyn {
            return Err(format!("路径不能以 `[` 开头: `{raw}`"));
        }
        let mut rest = &parts[1..];
        let root = match namespace_root(first) {
            Some("回合") => Root::Round,
            Some("角色") => {
                if first == "self" && rest.is_empty() {
                    Root::SelfRef
                } else {
                    Root::Role
                }
            }
            Some("roles") => Root::Roles,
            Some("物") => Root::Object,
            Some("关系") => Root::Relation,
            Some("matrix") => Root::Param,
            Some("orch") => {
                if matches!(rest.first(), Some((false, s)) if s == "matrix") {
                    rest = &rest[1..];
                }
                Root::Param
            }
            _ => Root::Local(first.clone()),
        };
        let mut segs = Vec::with_capacity(rest.len());
        for (is_dyn, text) in rest {
            if *is_dyn {
                segs.push(Seg::Dyn(Box::new(parse_expr(text)?)));
            } else {
                segs.push(Seg::Lit(text.clone()));
            }
        }
        Ok(Path { root, segs })
    }

    // True when this path is a bare local variable name with no field or index segments.
    pub fn is_local(&self) -> bool {
        matches!(self.root, Root::Local(_)) && self.segs.is_empty()
    }

    // Bare local variable name when `is_local()` is true.
    pub fn as_local(&self) -> Option<&str> {
        match &self.root {
            Root::Local(name) if self.segs.is_empty() => Some(name.as_str()),
            _ => None,
        }
    }

    // Map a static path onto the top-level static field it names (used by typecheck and `发完清空`).
    pub fn static_field(&self) -> Option<FieldRef<'_>> {
        match (&self.root, self.segs.as_slice()) {
            (Root::Round, [Seg::Lit(f)]) => Some(FieldRef {
                section: "回合",
                field: f,
                role: None,
            }),
            (Root::Object, [Seg::Lit(f)]) => Some(FieldRef {
                section: "物",
                field: f,
                role: None,
            }),
            (Root::Role, [Seg::Lit(f)]) => Some(FieldRef {
                section: "角色",
                field: f,
                role: None,
            }),
            (Root::Roles, [Seg::Lit(r), Seg::Lit(f)]) => Some(FieldRef {
                section: "角色",
                field: f,
                role: Some(r),
            }),
            (Root::Roles, [Seg::Dyn(_), Seg::Lit(f)]) => Some(FieldRef {
                section: "角色",
                field: f,
                role: None,
            }),
            _ => None,
        }
    }

    // Visit every nested expression inside dynamic `[...]` segments.
    pub fn visit_exprs(&self, f: &mut impl FnMut(&Expr)) {
        for seg in &self.segs {
            if let Seg::Dyn(e) = seg {
                e.visit(f);
            }
        }
    }

    // Format this path in the chosen dialect style, without redundant dots before `[`.
    pub fn fmt_style(&self, style: Style) -> String {
        let mut out = match &self.root {
            Root::Role => kw_name(NAMESPACES, "角色", style).to_string(),
            Root::SelfRef => "self".to_string(),
            Root::Roles => kw_name(NAMESPACES, "roles", style).to_string(),
            Root::Round => kw_name(NAMESPACES, "回合", style).to_string(),
            Root::Object => kw_name(NAMESPACES, "物", style).to_string(),
            Root::Relation => kw_name(NAMESPACES, "关系", style).to_string(),
            Root::Param => "matrix".to_string(),
            Root::Local(name) => name.clone(),
        };
        for seg in &self.segs {
            match seg {
                Seg::Lit(k) => {
                    out.push('.');
                    out.push_str(k);
                }
                Seg::Dyn(e) => {
                    out.push('[');
                    out.push_str(&e.fmt_style(style));
                    out.push(']');
                }
            }
        }
        out
    }
}

impl std::fmt::Display for Path {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.fmt_style(Style::Zh))
    }
}

impl serde::Serialize for Path {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.fmt_style(crate::score::syntax::lexicon::current_style()))
    }
}

impl<'de> serde::Deserialize<'de> for Path {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Path::parse(&String::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

// Map a runtime-resolved `(Root, &[String])` onto the static field it names.
pub fn static_field_resolved<'a>(root: &Root, segs: &'a [String]) -> Option<FieldRef<'a>> {
    match (root, segs) {
        (Root::Round, [f]) => Some(FieldRef {
            section: "回合",
            field: f,
            role: None,
        }),
        (Root::Object, [f]) => Some(FieldRef {
            section: "物",
            field: f,
            role: None,
        }),
        (Root::Role, [f]) => Some(FieldRef {
            section: "角色",
            field: f,
            role: None,
        }),
        (Root::Roles, [r, f]) => Some(FieldRef {
            section: "角色",
            field: f,
            role: Some(r),
        }),
        _ => None,
    }
}

// Split raw path text into `(is_dynamic, segment_text)` pairs, handling nested brackets.
fn split_raw(path: &str) -> Result<Vec<(bool, String)>, String> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut chars = path.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '.' => {
                if !buf.is_empty() {
                    out.push((false, std::mem::take(&mut buf)));
                }
            }
            '[' => {
                if !buf.is_empty() {
                    out.push((false, std::mem::take(&mut buf)));
                }
                let mut key = String::new();
                let mut depth = 1i32;
                for inner in chars.by_ref() {
                    if inner == '[' {
                        depth += 1;
                    } else if inner == ']' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    key.push(inner);
                }
                if depth != 0 {
                    return Err(format!("路径缺少闭合 `]`: `{path}`"));
                }
                out.push((true, key.trim().to_string()));
            }
            _ => buf.push(c),
        }
    }
    if !buf.is_empty() {
        out.push((false, buf));
    }
    Ok(out)
}
