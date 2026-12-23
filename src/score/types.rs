// Static type inference and checking for `.score.yml`.
use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use crate::exec::text::parse::{parse_format_slots, SlotKind};
use crate::lang::core::parser::{parse_expr, BinOp, CallArg, Expr, UnaryOp};
use crate::score::lexicon::keyword;
use crate::score::schema::{Cond, Score, SourceExpr, Step};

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

#[derive(Debug, Default)]
pub struct TypeReport {
    pub errors: Vec<String>,
    pub globals: BTreeMap<String, Ty>,
    pub action_slots: BTreeMap<String, BTreeMap<String, Ty>>,
}

impl TypeReport {
    pub fn format_types(&self) -> String {
        let mut lines = Vec::new();
        for (k, t) in &self.globals {
            lines.push(format!("  {k}: {}", t.display()));
        }
        for (act, slots) in &self.action_slots {
            if slots.is_empty() {
                continue;
            }
            let summary: Vec<String> = slots
                .iter()
                .map(|(k, v)| format!("{k}: {}", v.display()))
                .collect();
            lines.push(format!("  动作.{act}({}):", summary.join(", ")));
        }
        lines.join("\n")
    }
}

#[derive(Debug, Clone)]
struct TypeEnv {
    param_fields: BTreeMap<String, Ty>,
    role_fields: BTreeMap<String, Ty>,
    round_fields: BTreeMap<String, Ty>,
    objects: BTreeMap<String, Ty>,
    relations: BTreeSet<String>,
    action_slots: BTreeMap<String, BTreeMap<String, Ty>>,
}

impl TypeEnv {
    fn from_score(score: &Score) -> (Self, Vec<String>) {
        let mut errors = Vec::new();
        let mut param_fields = BTreeMap::new();
        for (k, v) in &score.params {
            param_fields.insert(k.clone(), infer_json(v));
        }

        let mut role_fields = BTreeMap::new();
        role_fields.insert("name".to_string(), Ty::Str);
        role_fields.insert("最新".to_string(), Ty::Str);
        for (k, v) in &score.role {
            role_fields.insert(k.clone(), infer_json(v));
        }

        let mut round_fields = BTreeMap::new();
        round_fields.insert("value".to_string(), Ty::Int);
        for (k, v) in &score.round {
            round_fields.insert(k.clone(), infer_json(v));
        }

        let mut objects = BTreeMap::new();
        for (k, v) in &score.objects {
            objects.insert(k.clone(), infer_object_root(v));
        }

        let relations: BTreeSet<String> = score.relations.keys().cloned().collect();

        let mut action_slots = BTreeMap::new();
        for (name, spec) in &score.actions {
            let mut slots = BTreeMap::new();
            match parse_format_slots(&spec.格式) {
                Ok(parsed) => {
                    for (slot_name, kind) in parsed {
                        let ty = match kind {
                            SlotKind::Str => Ty::Str,
                            SlotKind::Int => Ty::Int,
                            SlotKind::Float => Ty::Float,
                            SlotKind::Bool => Ty::Bool,
                        };
                        slots.insert(slot_name, ty);
                    }
                }
                Err(e) => {
                    errors.push(format!("动作 `{name}` 格式错误: {e}"));
                }
            }
            action_slots.insert(name.clone(), slots);
        }

        (
            Self {
                param_fields,
                role_fields,
                round_fields,
                objects,
                relations,
                action_slots,
            },
            errors,
        )
    }

    fn record_write(&mut self, path: &str, ty: Ty) {
        if matches!(ty, Ty::Unknown) {
            return;
        }
        let segs = static_segs(path);
        if segs.len() < 2 {
            return;
        }
        match segs[0].as_str() {
            "回合" | "round" | "bar" | "phase" => {
                let k = &segs[1];
                if segs.len() == 2 {
                    self.round_fields
                        .entry(k.clone())
                        .and_modify(|cur| *cur = Ty::join(cur.clone(), ty.clone()))
                        .or_insert(ty);
                }
            }
            "角色" | "role" | "voice" | "self" => {
                let k = &segs[1];
                if segs.len() == 2 {
                    self.role_fields
                        .entry(k.clone())
                        .and_modify(|cur| *cur = Ty::join(cur.clone(), ty.clone()))
                        .or_insert(ty);
                }
            }
            "roles" if segs.len() == 3 => {
                let k = &segs[2];
                self.role_fields
                    .entry(k.clone())
                    .and_modify(|cur| *cur = Ty::join(cur.clone(), ty.clone()))
                    .or_insert(ty);
            }
            "物" | "props" | "object" => {
                let k = &segs[1];
                if segs.len() == 2 {
                    self.objects
                        .entry(k.clone())
                        .and_modify(|cur| *cur = Ty::join(cur.clone(), ty.clone()))
                        .or_insert(ty);
                }
            }
            _ => {}
        }
    }

    fn record_push(&mut self, path: &str, elem_ty: Ty) {
        if matches!(elem_ty, Ty::Unknown) {
            return;
        }
        let segs = static_segs(path);
        if segs.len() < 2 {
            return;
        }
        let refine_list = |cur: &mut Ty, elem: Ty| match cur {
            Ty::List(inner) if matches!(**inner, Ty::Unknown) => {
                *inner = Box::new(elem);
            }
            Ty::List(inner) => {
                *inner = Box::new(Ty::join((**inner).clone(), elem));
            }
            _ => {}
        };
        match segs[0].as_str() {
            "回合" | "round" | "bar" | "phase" if segs.len() == 2 => {
                if let Some(cur) = self.round_fields.get_mut(&segs[1]) {
                    refine_list(cur, elem_ty);
                }
            }
            "角色" | "role" | "voice" | "self" if segs.len() == 2 => {
                if let Some(cur) = self.role_fields.get_mut(&segs[1]) {
                    refine_list(cur, elem_ty);
                }
            }
            "roles" if segs.len() == 3 => {
                if let Some(cur) = self.role_fields.get_mut(&segs[2]) {
                    refine_list(cur, elem_ty);
                }
            }
            "物" | "props" | "object" => {
                if segs.len() == 2 {
                    if let Some(cur) = self.objects.get_mut(&segs[1]) {
                        refine_list(cur, elem_ty);
                    }
                } else if segs.len() == 4 {
                    if let Some(Ty::Dict(inner)) = self.objects.get_mut(&segs[1]) {
                        if let Ty::Record(fields) = inner.as_mut() {
                            if let Some(cur) = fields.get_mut(&segs[3]) {
                                refine_list(cur, elem_ty);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn record_new(&mut self, collection: &str, fields: &BTreeMap<String, Ty>) {
        let mut rec = fields.clone();
        rec.insert("id".to_string(), Ty::Str);
        let entry_ty = Ty::Dict(Box::new(Ty::Record(rec)));
        self.objects
            .entry(collection.to_string())
            .and_modify(|cur| match cur {
                Ty::Dict(inner) if matches!(**inner, Ty::Unknown) => {
                    *cur = entry_ty.clone();
                }
                Ty::Dict(inner) => {
                    if let (Ty::Record(old), Ty::Dict(new_inner)) = (inner.as_mut(), &entry_ty) {
                        if let Ty::Record(new_fields) = new_inner.as_ref() {
                            for (fk, fv) in new_fields {
                                old.entry(fk.clone())
                                    .and_modify(|ov| *ov = Ty::join(ov.clone(), fv.clone()))
                                    .or_insert_with(|| fv.clone());
                            }
                        }
                    }
                }
                _ => *cur = Ty::join(cur.clone(), entry_ty.clone()),
            })
            .or_insert(entry_ty);
    }

    fn to_globals(&self) -> BTreeMap<String, Ty> {
        let mut out = BTreeMap::new();
        for (k, v) in &self.param_fields {
            out.insert(format!("matrix.{k}"), v.clone());
        }
        for (k, v) in &self.round_fields {
            out.insert(format!("round.{k}"), v.clone());
        }
        for (k, v) in &self.role_fields {
            out.insert(format!("role.{k}"), v.clone());
        }
        for (k, v) in &self.objects {
            out.insert(format!("物.{k}"), v.clone());
        }
        for k in &self.relations {
            out.insert(format!("关系.{k}"), Ty::Graph);
        }
        out
    }
}

pub fn typecheck_score(score: &Score) -> TypeReport {
    let (mut env, mut errors) = TypeEnv::from_score(score);

    // Multi-pass fixed-point inference so writes in one flow are visible in another.
    for _ in 0..4 {
        let mut dummy = Vec::new();
        collect_env_steps(&score.outline, &mut env, &mut BTreeMap::new(), &mut dummy);
        for steps in score.segments.values() {
            collect_env_steps(steps, &mut env, &mut BTreeMap::new(), &mut dummy);
        }
        for (act_name, act) in &score.actions {
            let mut locals = env.action_slots.get(act_name).cloned().unwrap_or_default();
            locals.insert("role".to_string(), Ty::Str);
            collect_env_steps(&act.执行, &mut env, &mut locals, &mut dummy);
        }
    }

    // Verification pass with populated environment.
    check_steps_types("大纲", &score.outline, &env, &mut BTreeMap::new(), &mut errors);
    for (seg_name, steps) in &score.segments {
        check_steps_types(
            &format!("流程.{seg_name}"),
            steps,
            &env,
            &mut BTreeMap::new(),
            &mut errors,
        );
    }
    for (act_name, act) in &score.actions {
        let mut locals = env.action_slots.get(act_name).cloned().unwrap_or_default();
        locals.insert("role".to_string(), Ty::Str);
        check_steps_types(
            &format!("动作.{act_name}"),
            &act.执行,
            &env,
            &mut locals,
            &mut errors,
        );
    }

    TypeReport {
        errors,
        globals: env.to_globals(),
        action_slots: env.action_slots,
    }
}

fn collect_env_steps(
    steps: &[Step],
    env: &mut TypeEnv,
    locals: &mut BTreeMap<String, Ty>,
    errors: &mut Vec<String>,
) {
    for step in steps {
        match step {
            Step::设(s) => {
                let ty = if let Some(expr) = &s.算 {
                    parse_expr(expr)
                        .map(|e| infer_expr(&e, env, locals, "", errors))
                        .unwrap_or(Ty::Unknown)
                } else {
                    s.值
                        .as_ref()
                        .map(|v| infer_data_json_env(v, env, locals, errors))
                        .unwrap_or(Ty::Null)
                };
                if !s.目标.contains('.') && !s.目标.contains('[') {
                    locals.insert(s.目标.clone(), ty);
                } else {
                    env.record_write(&s.目标, ty);
                }
            }
            Step::加入(s) => {
                let elem = infer_data_json_env(&s.值, env, locals, errors);
                if !s.目标.contains('.') && !s.目标.contains('[') {
                    if let Some(Ty::List(inner)) = locals.get_mut(&s.目标) {
                        if matches!(**inner, Ty::Unknown) {
                            *inner = Box::new(elem);
                        } else if !matches!(elem, Ty::Unknown) {
                            *inner = Box::new(Ty::join((**inner).clone(), elem));
                        }
                    }
                } else {
                    env.record_push(&s.目标, elem);
                }
            }
            Step::新建(s) => {
                let mut fields = BTreeMap::new();
                for (k, v) in &s.字段 {
                    fields.insert(k.clone(), infer_data_json_env(v, env, locals, errors));
                }
                env.record_new(&s.集合, &fields);
                if let Some(bind) = &s.记为 {
                    locals.insert(bind.clone(), Ty::Str);
                }
            }
            Step::遍历(s) => {
                let elem = infer_source_elem(&s.来源, env, locals, "", errors);
                let mut sub = locals.clone();
                sub.insert("序号".to_string(), Ty::Int);
                if let Some(bind) = &s.记为 {
                    sub.insert(bind.clone(), elem);
                }
                collect_env_steps(&s.步骤, env, &mut sub, errors);
            }
            Step::重复(s) => {
                let mut sub = locals.clone();
                sub.insert("序号".to_string(), Ty::Int);
                collect_env_steps(&s.步骤, env, &mut sub, errors);
            }
            Step::如果(s) => {
                collect_env_steps(&s.那么, env, &mut locals.clone(), errors);
                collect_env_steps(&s.否则, env, &mut locals.clone(), errors);
            }
            _ => {}
        }
    }
}

fn check_steps_types(
    ctx: &str,
    steps: &[Step],
    env: &TypeEnv,
    locals: &mut BTreeMap<String, Ty>,
    errors: &mut Vec<String>,
) {
    for (i, step) in steps.iter().enumerate() {
        let loc = format!("{ctx}[{i}]");
        match step {
            Step::设(s) => {
                let rhs_ty = if let Some(expr) = &s.算 {
                    match parse_expr(expr) {
                        Ok(ast) => infer_expr(&ast, env, locals, &loc, errors),
                        Err(_) => Ty::Unknown,
                    }
                } else {
                    s.值
                        .as_ref()
                        .map(|v| infer_data_json_env(v, env, locals, errors))
                        .unwrap_or(Ty::Null)
                };
                if !s.目标.contains('.') && !s.目标.contains('[') {
                    locals.insert(s.目标.clone(), rhs_ty);
                }
            }
            Step::如果(s) => {
                let (mut then_locals, mut else_locals) = (locals.clone(), locals.clone());
                if let Cond::Expr(expr_str) = &s.条件 {
                    if let Ok(ast) = parse_expr(expr_str) {
                        let _ = infer_expr(&ast, env, locals, &loc, errors);
                        apply_narrowing(&ast, env, &mut then_locals, &mut else_locals);
                    }
                }
                check_steps_types(&format!("{loc}.那么"), &s.那么, env, &mut then_locals, errors);
                check_steps_types(&format!("{loc}.否则"), &s.否则, env, &mut else_locals, errors);
            }
            Step::移除(s) => {
                if let Some(Cond::Expr(expr_str)) = &s.条件 {
                    if let Ok(ast) = parse_expr(expr_str) {
                        let elem = match lookup_path(&s.目标, env, locals) {
                            Ty::List(e) => *e,
                            _ => Ty::Unknown,
                        };
                        let mut sub = locals.clone();
                        sub.insert("项".to_string(), elem);
                        let _ = infer_expr(&ast, env, &sub, &loc, errors);
                    }
                }
            }
            Step::重复(s) => {
                let mut sub = locals.clone();
                sub.insert("序号".to_string(), Ty::Int);
                check_steps_types(&format!("{loc}.步骤"), &s.步骤, env, &mut sub, errors);
            }
            Step::遍历(s) => {
                let elem = infer_source_elem(&s.来源, env, locals, &loc, errors);
                let mut sub = locals.clone();
                sub.insert("序号".to_string(), Ty::Int);
                if let Some(bind) = &s.记为 {
                    sub.insert(bind.clone(), elem);
                }
                check_steps_types(&format!("{loc}.步骤"), &s.步骤, env, &mut sub, errors);
            }
            Step::新建(s) => {
                if let Some(bind) = &s.记为 {
                    locals.insert(bind.clone(), Ty::Str);
                }
            }
            _ => {}
        }
    }
}

fn apply_narrowing(
    cond: &Expr,
    env: &TypeEnv,
    then_locals: &mut BTreeMap<String, Ty>,
    else_locals: &mut BTreeMap<String, Ty>,
) {
    match cond {
        Expr::Call { name, args } if name == "存在" || name == "exists" => {
            if let Some(CallArg::Expr(Expr::Path(p))) = args.first() {
                if !p.contains('.') && !p.contains('[') {
                    let cur = lookup_path(p, env, then_locals);
                    then_locals.insert(p.clone(), cur.non_null());
                    else_locals.insert(p.clone(), Ty::Null);
                }
            }
        }
        Expr::Binary { op: BinOp::Ne, lhs, rhs } => {
            if let (Expr::Path(p), Expr::Null) | (Expr::Null, Expr::Path(p)) =
                (lhs.as_ref(), rhs.as_ref())
            {
                if !p.contains('.') && !p.contains('[') {
                    let cur = lookup_path(p, env, then_locals);
                    then_locals.insert(p.clone(), cur.non_null());
                    else_locals.insert(p.clone(), Ty::Null);
                }
            }
        }
        Expr::Binary { op: BinOp::Eq, lhs, rhs } => {
            if let (Expr::Path(p), Expr::Null) | (Expr::Null, Expr::Path(p)) =
                (lhs.as_ref(), rhs.as_ref())
            {
                if !p.contains('.') && !p.contains('[') {
                    let cur = lookup_path(p, env, else_locals);
                    then_locals.insert(p.clone(), Ty::Null);
                    else_locals.insert(p.clone(), cur.non_null());
                }
            }
        }
        _ => {}
    }
}

fn infer_source_elem(
    src: &SourceExpr,
    env: &TypeEnv,
    locals: &BTreeMap<String, Ty>,
    loc: &str,
    errors: &mut Vec<String>,
) -> Ty {
    match src {
        SourceExpr::Path(p) => {
            if let Ok(ast) = parse_expr(p) {
                match infer_expr(&ast, env, locals, loc, errors) {
                    Ty::List(elem) => *elem,
                    Ty::Dict(val) => *val,
                    _ => Ty::Unknown,
                }
            } else {
                Ty::Unknown
            }
        }
        SourceExpr::Filter { 筛选, .. } => {
            if 筛选 == "roles" {
                Ty::Str
            } else {
                match lookup_path(筛选, env, locals) {
                    Ty::List(elem) => *elem,
                    Ty::Dict(val) => *val,
                    _ => Ty::Unknown,
                }
            }
        }
    }
}

fn infer_expr(
    expr: &Expr,
    env: &TypeEnv,
    locals: &BTreeMap<String, Ty>,
    loc: &str,
    errors: &mut Vec<String>,
) -> Ty {
    let report = !loc.is_empty();
    match expr {
        Expr::Null => Ty::Null,
        Expr::Bool(_) => Ty::Bool,
        Expr::Num(n) => {
            if n.is_finite() && n.fract() == 0.0 {
                Ty::Int
            } else {
                Ty::Float
            }
        }
        Expr::Str(_) => Ty::Str,
        Expr::Path(p) => {
            if report {
                check_path_exists(p, env, locals, loc, errors);
            }
            lookup_path(p, env, locals)
        }
        Expr::List(items) => {
            let mut elem: Option<Ty> = None;
            for item in items {
                let t = infer_expr(item, env, locals, loc, errors);
                elem = Some(match elem {
                    Some(prev) => Ty::join(prev, t),
                    None => t,
                });
            }
            Ty::List(Box::new(elem.unwrap_or(Ty::Unknown)))
        }
        Expr::Unary { op, rhs } => {
            let rt = infer_expr(rhs, env, locals, loc, errors);
            match op {
                UnaryOp::Not => Ty::Bool,
                UnaryOp::Neg => {
                    if report && !matches!(rt, Ty::Unknown) && !rt.is_numeric_exact() {
                        errors.push(format!(
                            "{loc}: 一元负号 `-` 需要数字类型，实际为 `{}`{}",
                            rt.display(),
                            hint_for_numeric(&rt)
                        ));
                    }
                    rt
                }
            }
        }
        Expr::Binary { op, lhs, rhs } => {
            let lt = infer_expr(lhs, env, locals, loc, errors);
            let rt = infer_expr(rhs, env, locals, loc, errors);
            match op {
                BinOp::Or | BinOp::And => Ty::Bool,
                BinOp::Eq | BinOp::Ne | BinOp::In | BinOp::NotIn => Ty::Bool,
                BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    if report {
                        check_numeric_operand(loc, "大小比较左侧", &lt, errors);
                        check_numeric_operand(loc, "大小比较右侧", &rt, errors);
                    }
                    Ty::Bool
                }
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => {
                    if report {
                        if matches!(op, BinOp::Div | BinOp::Mod) && is_literal_zero(rhs) {
                            errors.push(format!("{loc}: 除数不能为字面量 `0`"));
                        }
                        check_numeric_operand(loc, "算术运算左侧", &lt, errors);
                        check_numeric_operand(loc, "算术运算右侧", &rt, errors);
                    }
                    if matches!(op, BinOp::Mod) {
                        Ty::Int
                    } else if matches!(lt, Ty::Float) || matches!(rt, Ty::Float) || matches!(op, BinOp::Div) {
                        Ty::Float
                    } else if matches!(lt, Ty::Int) && matches!(rt, Ty::Int) {
                        Ty::Int
                    } else {
                        Ty::Unknown
                    }
                }
            }
        }
        Expr::Call { name, args } => {
            let arg_tys: Vec<Ty> = args
                .iter()
                .map(|a| match a {
                    CallArg::Expr(e) | CallArg::Named { value: e, .. } => {
                        infer_expr(e, env, locals, loc, errors)
                    }
                })
                .collect();
            check_builtin_call(name, args, &arg_tys, env, locals, loc, report, errors)
        }
    }
}

fn check_numeric_operand(loc: &str, side: &str, ty: &Ty, errors: &mut Vec<String>) {
    if matches!(ty, Ty::Unknown) || ty.is_numeric_exact() {
        return;
    }
    errors.push(format!(
        "{loc}: {side}需要数字类型（int / float），实际为 `{}`{}",
        ty.display(),
        hint_for_numeric(ty)
    ));
}

fn hint_for_numeric(ty: &Ty) -> String {
    if *ty == Ty::Str {
        "（请先用 `转整数(...)` / `转小数(...)` 显式转换）".to_string()
    } else if ty.is_nullable() {
        "（可能为 null，请先用 `缺省(x, 0)` 或 `如果 存在(x)` 收窄）".to_string()
    } else {
        String::new()
    }
}

fn is_literal_zero(expr: &Expr) -> bool {
    matches!(expr, Expr::Num(n) if *n == 0.0)
}

fn check_builtin_call(
    name: &str,
    raw_args: &[CallArg],
    arg_tys: &[Ty],
    env: &TypeEnv,
    locals: &BTreeMap<String, Ty>,
    loc: &str,
    report: bool,
    errors: &mut Vec<String>,
) -> Ty {
    let arity_err = |min: usize, max: Option<usize>, errors: &mut Vec<String>| {
        if !report {
            return;
        }
        let n = arg_tys.len();
        let ok = n >= min && max.is_none_or(|m| n <= m);
        if !ok {
            let exp = match max {
                Some(m) if m == min => format!("{min}"),
                Some(m) => format!("{min}..={m}"),
                None => format!(">={min}"),
            };
            errors.push(format!("{loc}: 函数 `{name}` 期望 {exp} 个参数，实际传了 {n} 个"));
        }
    };

    match name {
        "存在" | "exists" => {
            arity_err(1, Some(1), errors);
            Ty::Bool
        }
        "筛选" | "filter" => {
            arity_err(1, None, errors);
            let elem = match raw_args.first() {
                Some(CallArg::Expr(Expr::Path(p))) => {
                    if p == "roles" {
                        Ty::Str
                    } else {
                        match lookup_path(p, env, locals) {
                            Ty::List(e) => *e,
                            Ty::Dict(v) => *v,
                            _ => Ty::Unknown,
                        }
                    }
                }
                _ => Ty::Unknown,
            };
            Ty::List(Box::new(elem))
        }
        "查找" | "find" => {
            arity_err(1, None, errors);
            let elem = match raw_args.first() {
                Some(CallArg::Expr(Expr::Path(p))) => {
                    if p == "roles" {
                        Ty::Str
                    } else {
                        match lookup_path(p, env, locals) {
                            Ty::List(e) => *e,
                            Ty::Dict(v) => *v,
                            _ => Ty::Unknown,
                        }
                    }
                }
                _ => Ty::Unknown,
            };
            Ty::nullable(elem)
        }
        "缺省" | "default" => {
            arity_err(2, Some(2), errors);
            match (arg_tys.first(), arg_tys.get(1)) {
                (Some(a), Some(b)) => Ty::join(a.non_null(), b.clone()),
                _ => Ty::Unknown,
            }
        }
        "转整数" | "to_int" => {
            arity_err(1, Some(1), errors);
            Ty::nullable(Ty::Int)
        }
        "转小数" | "to_float" => {
            arity_err(1, Some(1), errors);
            Ty::nullable(Ty::Float)
        }
        "转布尔" | "to_bool" => {
            arity_err(1, Some(1), errors);
            Ty::nullable(Ty::Bool)
        }
        "限制范围" | "clamp" => {
            arity_err(3, Some(3), errors);
            if report {
                for (idx, t) in arg_tys.iter().enumerate() {
                    check_numeric_operand(loc, &format!("`{name}` 第 {} 个参数", idx + 1), t, errors);
                }
            }
            Ty::Float
        }
        "最大" | "max" | "最小" | "min" => {
            arity_err(1, None, errors);
            if report {
                for (idx, t) in arg_tys.iter().enumerate() {
                    check_numeric_operand(loc, &format!("`{name}` 第 {} 个参数", idx + 1), t, errors);
                }
            }
            Ty::Float
        }
        "取整" | "floor" => {
            arity_err(1, Some(1), errors);
            if report {
                if let Some(t) = arg_tys.first() {
                    check_numeric_operand(loc, &format!("`{name}` 参数"), t, errors);
                }
            }
            Ty::Int
        }
        "概率" | "chance" => {
            arity_err(1, Some(1), errors);
            if report {
                if let Some(t) = arg_tys.first() {
                    check_numeric_operand(loc, &format!("`{name}` 参数"), t, errors);
                }
            }
            Ty::Bool
        }
        "随机小数" | "rand_float" => {
            arity_err(2, Some(2), errors);
            Ty::Float
        }
        "随机整数" | "rand_int" => {
            arity_err(2, Some(2), errors);
            Ty::Int
        }
        "选一个" | "choose" | "pick" => {
            arity_err(1, Some(1), errors);
            match arg_tys.first() {
                Some(Ty::List(e)) => Ty::nullable(*e.clone()),
                _ => Ty::Unknown,
            }
        }
        "洗牌" | "shuffle" => {
            arity_err(1, Some(1), errors);
            arg_tys.first().cloned().unwrap_or(Ty::List(Box::new(Ty::Unknown)))
        }
        "计数" | "count" => {
            arity_err(1, Some(1), errors);
            Ty::Int
        }
        "取前" | "take" => {
            arity_err(2, Some(2), errors);
            if report {
                if let Some(t) = arg_tys.get(1) {
                    check_numeric_operand(loc, &format!("`{name}` 第 2 个参数"), t, errors);
                }
            }
            arg_tys.first().cloned().unwrap_or(Ty::List(Box::new(Ty::Unknown)))
        }
        "排序" | "sort" => {
            arity_err(1, Some(3), errors);
            arg_tys.first().cloned().unwrap_or(Ty::List(Box::new(Ty::Unknown)))
        }
        "包含" | "contains" => {
            arity_err(2, Some(2), errors);
            Ty::Bool
        }
        "差集" | "difference" => {
            arity_err(2, None, errors);
            arg_tys.first().cloned().unwrap_or(Ty::List(Box::new(Ty::Unknown)))
        }
        "按比例分配" | "allocate" => {
            arity_err(2, Some(3), errors);
            let elem = match arg_tys.get(1) {
                Some(Ty::Record(fields)) if !fields.is_empty() => {
                    if fields.keys().all(|k| k.parse::<i64>().is_ok()) {
                        Ty::Int
                    } else if fields.keys().all(|k| k.parse::<f64>().is_ok()) {
                        Ty::Float
                    } else if fields.keys().all(|k| k == "true" || k == "false") {
                        Ty::Bool
                    } else {
                        Ty::Str
                    }
                }
                _ => Ty::Unknown,
            };
            Ty::List(Box::new(elem))
        }
        "拼接" | "concat" | "join" => {
            arity_err(1, None, errors);
            Ty::Str
        }
        "反向" | "reverse" | "双向" | "mutual" => {
            arity_err(2, Some(2), errors);
            Ty::List(Box::new(Ty::Str))
        }
        "共同连接" | "common" | "几步可达" | "reachable" => {
            arity_err(3, Some(3), errors);
            Ty::List(Box::new(Ty::Str))
        }
        "连出数" | "out_degree" | "连入数" | "in_degree" => {
            arity_err(2, Some(2), errors);
            Ty::Int
        }
        "最短距离" | "distance" => {
            arity_err(3, Some(3), errors);
            Ty::Int
        }
        "变双向" | "symmetrize" | "反转" | "transpose" => {
            arity_err(1, Some(1), errors);
            Ty::Graph
        }
        "合并关系" | "merge" | "共同关系" | "intersect" | "减去关系" | "subtract" => {
            arity_err(2, Some(2), errors);
            Ty::Graph
        }
        "随机重连" | "rewire" | "按概率连边" | "connect_by_prob" => {
            arity_err(3, Some(3), errors);
            Ty::Graph
        }
        other => {
            if report {
                let mut candidates = Vec::new();
                for k in keyword::OPERATORS
                    .iter()
                    .chain(keyword::GRAPH_OPS.iter())
                    .chain(keyword::QUERY_FUNCS.iter())
                {
                    candidates.push(k.zh);
                    candidates.extend(k.en.split('|'));
                }
                let hint = closest_match(other, &candidates)
                    .map(|s| format!("（你是不是想写 `{s}`？）"))
                    .unwrap_or_default();
                errors.push(format!("{loc}: 未知函数 `{other}`{hint}"));
            }
            Ty::Unknown
        }
    }
}

fn check_path_exists(
    path: &str,
    env: &TypeEnv,
    locals: &BTreeMap<String, Ty>,
    loc: &str,
    errors: &mut Vec<String>,
) {
    let segs = static_segs(path);
    let Some(first) = segs.first().map(String::as_str) else {
        return;
    };
    let rest = &segs[1..];
    match first {
        "回合" | "round" | "bar" | "phase" => {
            if let Some(field) = rest.first() {
                if !env.round_fields.contains_key(field) && !is_dynamic_key(field) {
                    let keys: Vec<&str> = env.round_fields.keys().map(String::as_str).collect();
                    let hint = closest_match(field, &keys)
                        .map(|s| format!("（你是不是想写 `round.{s}`？）"))
                        .unwrap_or_default();
                    errors.push(format!("{loc}: 未声明的回合字段 `{path}`{hint}"));
                }
            }
        }
        "角色" | "role" | "voice" | "self" => {
            if first == "self" && rest.is_empty() {
                return;
            }
            if let Some(field) = rest.first() {
                if !env.role_fields.contains_key(field) && !is_dynamic_key(field) {
                    let keys: Vec<&str> = env.role_fields.keys().map(String::as_str).collect();
                    let hint = closest_match(field, &keys)
                        .map(|s| format!("（你是不是想写 `role.{s}`？）"))
                        .unwrap_or_default();
                    errors.push(format!("{loc}: 未声明的角色字段 `{path}`{hint}"));
                }
            }
        }
        "关系" | "chord" | "relation" => {
            if let Some(rel) = rest.first() {
                if !env.relations.contains(rel) && !is_dynamic_key(rel) {
                    let keys: Vec<&str> = env.relations.iter().map(String::as_str).collect();
                    let hint = closest_match(rel, &keys)
                        .map(|s| format!("（你是不是想写 `关系.{s}`？）"))
                        .unwrap_or_default();
                    errors.push(format!("{loc}: 未声明的关系 `{rel}`{hint}"));
                }
            }
        }
        "matrix" | "orch" => {
            if !env.param_fields.is_empty() {
                let sub = if first == "orch" && rest.first().map(String::as_str) == Some("matrix") {
                    &rest[1..]
                } else {
                    rest
                };
                if let Some(key) = sub.first() {
                    if !env.param_fields.contains_key(key) && !is_dynamic_key(key) {
                        let keys: Vec<&str> = env.param_fields.keys().map(String::as_str).collect();
                        let hint = closest_match(key, &keys)
                            .map(|s| format!("（你是不是想写 `matrix.{s}`？）"))
                            .unwrap_or_default();
                        errors.push(format!("{loc}: 未声明的参数 `{path}`{hint}"));
                    }
                }
            }
        }
        "roles" | "物" | "props" | "object" => {}
        other => {
            if !locals.contains_key(other) && other != "序号" && other != "项" {
                let mut keys: Vec<&str> = locals.keys().map(String::as_str).collect();
                keys.push("self");
                keys.push("roles");
                let hint = closest_match(other, &keys)
                    .map(|s| format!("（你是不是想写 `{s}`？）"))
                    .unwrap_or_default();
                errors.push(format!("{loc}: 未定义的变量或路径 `{path}`{hint}"));
            }
        }
    }
}

fn lookup_path(path: &str, env: &TypeEnv, locals: &BTreeMap<String, Ty>) -> Ty {
    let segs = static_segs(path);
    let Some(first) = segs.first().map(String::as_str) else {
        return Ty::Unknown;
    };
    let rest = &segs[1..];
    match first {
        "回合" | "round" | "bar" | "phase" => match rest.split_first() {
            Some((k, tail)) => env
                .round_fields
                .get(k)
                .map(|t| descend_ty(t, tail))
                .unwrap_or(Ty::Unknown),
            None => Ty::Record(env.round_fields.clone()),
        },
        "角色" | "role" | "voice" | "self" => {
            if first == "self" && rest.is_empty() {
                return Ty::Str;
            }
            match rest.split_first() {
                Some((k, tail)) => env
                    .role_fields
                    .get(k)
                    .map(|t| descend_ty(t, tail))
                    .unwrap_or(Ty::Unknown),
                None => Ty::Record(env.role_fields.clone()),
            }
        }
        "roles" => {
            if rest.is_empty() {
                Ty::List(Box::new(Ty::Str))
            } else if rest.len() == 1 {
                Ty::Record(env.role_fields.clone())
            } else {
                env.role_fields
                    .get(&rest[1])
                    .map(|t| descend_ty(t, &rest[2..]))
                    .unwrap_or(Ty::Unknown)
            }
        }
        "物" | "props" | "object" => match rest.split_first() {
            Some((k, tail)) => env
                .objects
                .get(k)
                .map(|t| descend_ty(t, tail))
                .unwrap_or(Ty::Unknown),
            None => Ty::Record(env.objects.clone()),
        },
        "关系" | "chord" | "relation" => {
            if rest.is_empty() {
                Ty::Dict(Box::new(Ty::Graph))
            } else if rest.len() == 1 {
                Ty::Graph
            } else if rest.len() == 2 {
                Ty::List(Box::new(Ty::Str))
            } else {
                Ty::Str
            }
        }
        "matrix" | "orch" => {
            let sub = if first == "orch" && rest.first().map(String::as_str) == Some("matrix") {
                &rest[1..]
            } else {
                rest
            };
            match sub.split_first() {
                Some((k, tail)) => env
                    .param_fields
                    .get(k)
                    .map(|t| descend_ty(t, tail))
                    .unwrap_or(Ty::Unknown),
                None => {
                    if env.param_fields.is_empty() {
                        Ty::Unknown
                    } else {
                        Ty::Record(env.param_fields.clone())
                    }
                }
            }
        }
        other => match locals.get(other) {
            Some(t) => {
                if rest.is_empty() {
                    t.clone()
                } else if *t == Ty::Str {
                    // Runtime deref of a local string ID into roles or object collections.
                    env.role_fields
                        .get(&rest[0])
                        .map(|ft| descend_ty(ft, &rest[1..]))
                        .unwrap_or(Ty::Unknown)
                } else {
                    descend_ty(t, rest)
                }
            }
            None => Ty::Unknown,
        },
    }
}

fn descend_ty(cur: &Ty, segs: &[String]) -> Ty {
    if segs.is_empty() {
        return cur.clone();
    }
    let head = &segs[0];
    let tail = &segs[1..];
    match cur {
        Ty::List(elem) => descend_ty(elem, tail),
        Ty::Dict(val) => descend_ty(val, tail),
        Ty::Record(fields) => {
            if is_dynamic_key(head) {
                let mut acc: Option<Ty> = None;
                for v in fields.values() {
                    let next = descend_ty(v, tail);
                    acc = Some(match acc {
                        Some(prev) => Ty::join(prev, next),
                        None => next,
                    });
                }
                match acc {
                    Some(t) => Ty::nullable(t),
                    None => Ty::Null,
                }
            } else {
                fields
                    .get(head)
                    .map(|t| descend_ty(t, tail))
                    .unwrap_or(Ty::Unknown)
            }
        }
        Ty::Graph => {
            if tail.is_empty() {
                Ty::List(Box::new(Ty::Str))
            } else {
                Ty::Str
            }
        }
        Ty::Union(parts) => {
            let mut acc: Option<Ty> = None;
            for p in parts {
                if *p == Ty::Null {
                    continue;
                }
                let next = descend_ty(p, segs);
                acc = Some(match acc {
                    Some(prev) => Ty::join(prev, next),
                    None => next,
                });
            }
            acc.unwrap_or(Ty::Unknown)
        }
        _ => Ty::Unknown,
    }
}

fn static_segs(path: &str) -> Vec<String> {
    let mut segs = Vec::new();
    let mut buf = String::new();
    let mut chars = path.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '.' => {
                if !buf.is_empty() {
                    segs.push(std::mem::take(&mut buf));
                }
            }
            '[' => {
                if !buf.is_empty() {
                    segs.push(std::mem::take(&mut buf));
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
                segs.push(format!("[{}]", key.trim()));
            }
            _ => buf.push(c),
        }
    }
    if !buf.is_empty() {
        segs.push(buf);
    }
    segs
}

fn is_dynamic_key(seg: &str) -> bool {
    seg.starts_with('[') && seg.ends_with(']')
}

fn infer_json(v: &Value) -> Ty {
    match v {
        Value::Null => Ty::Null,
        Value::Bool(_) => Ty::Bool,
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                Ty::Int
            } else {
                Ty::Float
            }
        }
        Value::String(_) => Ty::Str,
        Value::Array(arr) => {
            let mut elem: Option<Ty> = None;
            for item in arr {
                let t = infer_json(item);
                elem = Some(match elem {
                    Some(prev) => Ty::join(prev, t),
                    None => t,
                });
            }
            Ty::List(Box::new(elem.unwrap_or(Ty::Unknown)))
        }
        Value::Object(map) => {
            let mut fields = BTreeMap::new();
            for (k, val) in map {
                fields.insert(k.clone(), infer_json(val));
            }
            Ty::Record(fields)
        }
    }
}

fn infer_data_json_env(
    v: &Value,
    env: &TypeEnv,
    locals: &BTreeMap<String, Ty>,
    errors: &mut Vec<String>,
) -> Ty {
    if let Value::String(s) = v {
        if s.contains("{{") && s.contains("}}") {
            let t = s.trim();
            if let Some(inner) = t.strip_prefix("{{").and_then(|r| r.strip_suffix("}}")) {
                if !inner.contains("{{") && !inner.contains("}}") {
                    if let Ok(ast) = parse_expr(inner.trim()) {
                        return infer_expr(&ast, env, locals, "", errors);
                    }
                    return Ty::Unknown;
                }
            }
            return Ty::Str;
        }
    }
    match v {
        Value::Array(arr) => {
            let mut elem: Option<Ty> = None;
            for item in arr {
                let t = infer_data_json_env(item, env, locals, errors);
                elem = Some(match elem {
                    Some(prev) => Ty::join(prev, t),
                    None => t,
                });
            }
            Ty::List(Box::new(elem.unwrap_or(Ty::Unknown)))
        }
        Value::Object(map) => {
            let mut fields = BTreeMap::new();
            for (k, val) in map {
                fields.insert(k.clone(), infer_data_json_env(val, env, locals, errors));
            }
            Ty::Record(fields)
        }
        other => infer_json(other),
    }
}

fn infer_object_root(v: &Value) -> Ty {
    match v {
        Value::Object(map) if map.is_empty() => Ty::Dict(Box::new(Ty::Unknown)),
        Value::Object(map) if map.values().all(Value::is_object) => {
            let mut merged = BTreeMap::new();
            for sub in map.values() {
                if let Value::Object(fields) = sub {
                    for (fk, fv) in fields {
                        let ft = infer_json(fv);
                        merged
                            .entry(fk.clone())
                            .and_modify(|cur: &mut Ty| *cur = Ty::join(cur.clone(), ft.clone()))
                            .or_insert(ft);
                    }
                }
            }
            Ty::Dict(Box::new(Ty::Record(merged)))
        }
        other => infer_json(other),
    }
}

fn closest_match<'a>(target: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let mut best: Option<(&str, usize)> = None;
    for &cand in candidates {
        let d = edit_distance(target, cand);
        if d > 0 && d <= 2 && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((cand, d));
        }
    }
    best.map(|(s, _)| s)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (m, n) = (a.len(), b.len());
    let mut dp = vec![vec![0usize; n + 1]; m + 1];
    for (i, row) in dp.iter_mut().enumerate().take(m + 1) {
        row[0] = i;
    }
    for (j, cell) in dp[0].iter_mut().enumerate().take(n + 1) {
        *cell = j;
    }
    for i in 1..=m {
        for j in 1..=n {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            dp[i][j] = (dp[i - 1][j] + 1)
                .min(dp[i][j - 1] + 1)
                .min(dp[i - 1][j - 1] + cost);
        }
    }
    dp[m][n]
}
