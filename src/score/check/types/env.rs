// The global type environment assembled from a score's static sections, plus accumulation of writes from flows.
use std::collections::{BTreeMap, BTreeSet};

use crate::score::schema::{field_default, field_range, Score};
use crate::score::syntax::lexicon::ROLE_FIELDS;
use crate::score::syntax::path::{Path, Root, Seg};
use crate::score::syntax::slot::{parse_format_slots, SlotKind};

use super::infer::infer_expr;
use super::value::infer_json;
use super::Ty;

#[derive(Debug, Clone)]
pub(super) struct TypeEnv {
    pub(super) param_fields: BTreeMap<String, Ty>,
    pub(super) role_fields: BTreeMap<String, Ty>,
    pub(super) round_fields: BTreeMap<String, Ty>,
    pub(super) objects: BTreeMap<String, Ty>,
    pub(super) relations: BTreeSet<String>,
    pub(super) action_slots: BTreeMap<String, BTreeMap<String, Ty>>,
    pub(super) func_params: BTreeMap<String, Vec<String>>,
    pub(super) ranged: BTreeSet<String>,
}

impl TypeEnv {
    pub(super) fn from_score(score: &Score) -> (Self, Vec<String>) {
        let mut errors = Vec::new();
        let param_fields = score
            .params
            .iter()
            .map(|(k, v)| (k.clone(), infer_json(v)))
            .collect();

        let mut role_fields: BTreeMap<String, Ty> = BTreeMap::new();
        for k in ROLE_FIELDS {
            let ty = if k.zh == "动作" {
                Ty::Dict(Box::new(Ty::Unknown))
            } else {
                Ty::Str
            };
            for spelling in k.aliases() {
                role_fields.insert(spelling.to_string(), ty.clone());
            }
        }
        for (k, v) in &score.role {
            if crate::score::syntax::lexicon::resolve_role_field(k) == Some("动作") {
                continue;
            }
            role_fields.insert(k.clone(), infer_json(field_default(v)));
        }

        let mut round_fields = BTreeMap::from([("value".to_string(), Ty::Int)]);
        for (k, v) in &score.round {
            round_fields.insert(k.clone(), infer_json(field_default(v)));
        }

        let objects = score
            .objects
            .iter()
            .map(|(k, v)| (k.clone(), super::value::infer_object_root(field_default(v))))
            .collect();
        let relations = score.relations.keys().cloned().collect();
        let ranged = collect_ranged(score);

        let func_params = score
            .funcs
            .iter()
            .map(|(k, v)| (k.clone(), v.参数.clone()))
            .collect();

        let mut env = Self {
            param_fields,
            role_fields,
            round_fields,
            objects,
            relations,
            action_slots: BTreeMap::new(),
            func_params,
            ranged,
        };

        let empty_locals = BTreeMap::new();
        for (name, spec) in &score.actions {
            let mut slots = BTreeMap::new();
            match parse_format_slots(&spec.格式) {
                Ok(parsed) => {
                    for (slot_name, kind) in parsed {
                        if let SlotKind::Expr { source, field } = &kind {
                            let loc = format!("动作.{name}.槽位.{slot_name}");
                            let _ = infer_expr(source, &env, &empty_locals, &loc, &mut errors);
                            if let Some(f) = field {
                                if !env.role_fields.contains_key(f) {
                                    errors.push(format!(
                                        "{loc}: 引用了未声明的匹配字段 `{f}`"
                                    ));
                                }
                            }
                        }
                        slots.insert(slot_name, slot_kind_ty(&kind));
                    }
                }
                Err(e) => errors.push(format!("动作 `{name}` 格式错误: {e}")),
            }
            env.action_slots.insert(name.clone(), slots);
        }

        (env, errors)
    }

    pub(super) fn is_ranged_path(&self, path: &Path) -> bool {
        let Some(target) = path.static_field() else {
            return false;
        };
        self.ranged
            .contains(&format!("{}.{}", target.section, target.field))
    }

    fn target_field(&mut self, path: &Path) -> Option<(&mut BTreeMap<String, Ty>, String)> {
        let target = path.static_field()?;
        let fields = match target.section {
            "回合" => &mut self.round_fields,
            "角色" => &mut self.role_fields,
            "物" => &mut self.objects,
            _ => return None,
        };
        Some((fields, target.field.to_string()))
    }

    pub(super) fn record_write(&mut self, path: &Path, ty: Ty) {
        if matches!(ty, Ty::Unknown) {
            return;
        }
        if let Some((fields, key)) = self.target_field(path) {
            fields
                .entry(key)
                .and_modify(|cur| *cur = Ty::join(cur.clone(), ty.clone()))
                .or_insert(ty);
        }
    }

    pub(super) fn record_push(&mut self, path: &Path, elem_ty: Ty) {
        if matches!(elem_ty, Ty::Unknown) {
            return;
        }
        if path.root == Root::Object && path.segs.len() == 3 {
            if let (Seg::Lit(col), Seg::Lit(field)) = (&path.segs[0], &path.segs[2]) {
                if let Some(Ty::Dict(inner)) = self.objects.get_mut(col) {
                    if let Ty::Record(fields) = inner.as_mut() {
                        if let Some(cur) = fields.get_mut(field) {
                            refine_list(cur, elem_ty);
                        }
                    }
                }
            }
            return;
        }
        if let Some((fields, key)) = self.target_field(path) {
            if let Some(cur) = fields.get_mut(&key) {
                refine_list(cur, elem_ty);
            }
        }
    }

    pub(super) fn record_new(&mut self, collection: &str, fields: &BTreeMap<String, Ty>) {
        let mut rec = fields.clone();
        rec.insert("id".to_string(), Ty::Str);
        let entry_ty = Ty::Dict(Box::new(Ty::Record(rec)));
        self.objects
            .entry(collection.to_string())
            .and_modify(|cur| *cur = join_record(cur.clone(), &entry_ty))
            .or_insert(entry_ty);
    }

    pub(super) fn to_globals(&self) -> BTreeMap<String, Ty> {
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

fn slot_kind_ty(kind: &SlotKind) -> Ty {
    match kind {
        SlotKind::Str | SlotKind::Expr { .. } => Ty::Str,
        SlotKind::Int => Ty::Int,
        SlotKind::Float => Ty::Float,
        SlotKind::Bool => Ty::Bool,
    }
}

fn refine_list(cur: &mut Ty, elem: Ty) {
    if let Ty::List(inner) = cur {
        *inner = Box::new(if matches!(**inner, Ty::Unknown) {
            elem
        } else {
            Ty::join((**inner).clone(), elem)
        });
    }
}

fn join_record(cur: Ty, entry_ty: &Ty) -> Ty {
    let (Ty::Dict(inner), Ty::Dict(new_inner)) = (&cur, entry_ty) else {
        return Ty::join(cur, entry_ty.clone());
    };
    if matches!(**inner, Ty::Unknown) {
        return entry_ty.clone();
    }
    let (Ty::Record(old), Ty::Record(new_fields)) = (inner.as_ref(), new_inner.as_ref()) else {
        return cur;
    };
    let mut merged = old.clone();
    for (fk, fv) in new_fields {
        merged
            .entry(fk.clone())
            .and_modify(|ov| *ov = Ty::join(ov.clone(), fv.clone()))
            .or_insert_with(|| fv.clone());
    }
    Ty::Dict(Box::new(Ty::Record(merged)))
}

fn collect_ranged(score: &Score) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for section in ["角色", "回合", "物"] {
        let Some(map) = score.section_map(section) else {
            continue;
        };
        for (field, val) in map {
            if field_range(val).is_some() {
                out.insert(format!("{section}.{field}"));
            }
        }
    }
    out
}
