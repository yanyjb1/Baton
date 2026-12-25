// Template body tree built from `{{...}}` pieces; shared by rendering, static checks, and converts.
use crate::score::syntax::brace::{self, Block, Piece};

#[derive(Debug)]
pub enum Node {
    Text(String),
    Placeholder(String),
    If {
        cond: String,
        then_nodes: Vec<Node>,
        elif_branches: Vec<(String, Vec<Node>)>,
        else_nodes: Vec<Node>,
    },
    Each {
        source: String,
        bind: String,
        body: Vec<Node>,
    },
}

enum Stop {
    End,
    ElseIf(String),
    Else,
    Close(&'static str),
}

// Parse a template body into nested nodes, rejecting mismatched, stray, or unclosed block tags.
pub fn parse(body: &str) -> Result<Vec<Node>, String> {
    let mut pieces = brace::pieces(body);
    let (nodes, _) = parse_nodes(&mut pieces, None)?;
    Ok(nodes)
}

fn parse_nodes<'a, I: Iterator<Item = Piece<'a>>>(
    pieces: &mut I,
    open: Option<&'static str>,
) -> Result<(Vec<Node>, Stop), String> {
    let mut nodes = Vec::new();
    while let Some(piece) = pieces.next() {
        if !piece.text.is_empty() {
            nodes.push(Node::Text(piece.text.to_string()));
        }
        let Some(tag) = piece.tag else {
            return Ok((nodes, Stop::End));
        };
        match brace::block(tag) {
            Some(Block::Close(kind)) => match open {
                None => return Err(format!("`{{{{{tag}}}}}` 多余")),
                Some(o) if o != kind => {
                    return Err(format!("`{{{{{tag}}}}}` 与未闭合的 `{o}` 不匹配"));
                }
                Some(_) => return Ok((nodes, Stop::Close(kind))),
            },
            Some(Block::ElseIf(cond)) => {
                if open == Some("如果") {
                    return Ok((nodes, Stop::ElseIf(cond.to_string())));
                }
                return Err(format!("`{{{{{tag}}}}}` 多余"));
            }
            Some(Block::Else) => {
                if open == Some("如果") {
                    return Ok((nodes, Stop::Else));
                }
                return Err(format!("`{{{{{tag}}}}}` 多余"));
            }
            Some(Block::If(cond)) => {
                let (then_nodes, mut stop) = parse_nodes(pieces, Some("如果"))?;
                let mut elif_branches = Vec::new();
                while let Stop::ElseIf(next_cond) = stop {
                    let (arm_nodes, next_stop) = parse_nodes(pieces, Some("如果"))?;
                    elif_branches.push((next_cond, arm_nodes));
                    stop = next_stop;
                }
                let else_nodes = match stop {
                    Stop::Else => {
                        let (else_nodes, close) = parse_nodes(pieces, Some("如果"))?;
                        if !matches!(close, Stop::Close("如果")) {
                            return Err("有未闭合的 `如果` 块".to_string());
                        }
                        else_nodes
                    }
                    Stop::Close("如果") => Vec::new(),
                    _ => return Err("有未闭合的 `如果` 块".to_string()),
                };
                nodes.push(Node::If {
                    cond: cond.to_string(),
                    then_nodes,
                    elif_branches,
                    else_nodes,
                });
            }
            Some(Block::Each(header)) => {
                let (source, bind) = parse_each_header(header);
                let (body, stop) = parse_nodes(pieces, Some("遍历"))?;
                if !matches!(stop, Stop::Close("遍历")) {
                    return Err("有未闭合的 `遍历` 块".to_string());
                }
                nodes.push(Node::Each { source, bind, body });
            }
            None => nodes.push(Node::Placeholder(tag.to_string())),
        }
    }
    Ok((nodes, Stop::End))
}

// `变量 in 来源` header of an `{{遍历 ...}}` block; a bare source binds to the default `项`.
pub fn parse_each_header(rest: &str) -> (String, String) {
    let rest = rest.trim();
    if let Some((bind, src)) = rest.split_once(" in ") {
        (src.trim().to_string(), bind.trim().to_string())
    } else {
        (rest.to_string(), "项".to_string())
    }
}
