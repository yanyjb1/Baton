// Pure `a.b[key].c` path splitting shared by the static type checker and the runtime path resolver.

// One path segment: a literal key, or a dynamic bracket key holding the raw inner expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seg {
    Lit(String),
    Dyn(String),
}

// Split a path into literal and dynamic-bracket segments; nested brackets stay inside one Dyn.
pub fn split(path: &str) -> Vec<Seg> {
    let mut segs = Vec::new();
    let mut buf = String::new();
    let mut chars = path.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '.' => {
                if !buf.is_empty() {
                    segs.push(Seg::Lit(std::mem::take(&mut buf)));
                }
            }
            '[' => {
                if !buf.is_empty() {
                    segs.push(Seg::Lit(std::mem::take(&mut buf)));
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
                segs.push(Seg::Dyn(key.trim().to_string()));
            }
            _ => buf.push(c),
        }
    }
    if !buf.is_empty() {
        segs.push(Seg::Lit(buf));
    }
    segs
}

// Static segments with bracket keys rendered as `[expr]` markers, as the type checker expects.
pub fn static_segs(path: &str) -> Vec<String> {
    split(path)
        .into_iter()
        .map(|s| match s {
            Seg::Lit(k) => k,
            Seg::Dyn(e) => format!("[{e}]"),
        })
        .collect()
}

// True when `path` is a bare local variable name rather than a namespaced or indexed path.
pub fn is_local(path: &str) -> bool {
    !path.contains('.') && !path.contains('[')
}
