// The global type environment assembled from a score's static sections, plus accumulation of writes from flows.
use std::collections::{BTreeMap, BTreeSet};

use crate::score::schema::Score;
use crate::score::syntax::lexicon::ROLE_FIELDS;
use crate::score::syntax::slot::{parse_format_slots, SlotKind};

use super::path::static_segs;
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
}

impl TypeEnv {
    pub(super) fn from_score(score: &Score) -> (Self, Vec<String>) {
        let mut errors = Vec::new();
        let mut param_fields = BTreeMap::new();
        for (k, v) in &score.params {
            param_fields.insert(k.clone(), infer_json(v));
        }

        let mut role_fields = BTreeMap::new();
        for k in ROLE_FIELDS {
            for spelling in
                k.zh.split('|')
                    .chain(k.en.split('|'))
                    .chain(k.score.split('|'))
            {
                role_fields.insert(spelling.to_string(), Ty::Str);
            }
        }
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
            objects.insert(k.clone(), super::value::infer_object_root(v));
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

        let func_params: BTreeMap<String, Vec<String>> = score
            .funcs
            .iter()
            .map(|(k, v)| (k.clone(), v.参数.clone()))
            .collect();

        (
            Self {
                param_fields,
                role_fields,
                round_fields,
                objects,
                relations,
                action_slots,
                func_params,
            },
            errors,
        )
    }

    pub(super) fn record_write(&mut self, path: &str, ty: Ty) {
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

    pub(super) fn record_push(&mut self, path: &str, elem_ty: Ty) {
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

    pub(super) fn record_new(&mut self, collection: &str, fields: &BTreeMap<String, Ty>) {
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
