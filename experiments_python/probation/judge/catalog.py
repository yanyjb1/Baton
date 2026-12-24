# Roster of the 8 trial employees: identity/persona come from employees.csv,
# while state-machine-only fields (pair_id, init_skill, init_money) stay here.

import csv
from pathlib import Path

EMPLOYEES_CSV = Path(__file__).resolve().parent.parent / "employees.csv"
ROLE_PREFIX = "员工"

_STATE_META = {
    "陈明远": {"pair_id": "P1", "init_skill": "排版美化", "init_money": 420},
    "沈明萱": {"pair_id": "P1", "init_skill": "排版美化", "init_money": 420},
    "周子轩": {"pair_id": "P2", "init_skill": "数据分析", "init_money": 460},
    "许子晴": {"pair_id": "P2", "init_skill": "数据分析", "init_money": 460},
    "林致远": {"pair_id": "P3", "init_skill": "文案策划", "init_money": 380},
    "唐致宁": {"pair_id": "P3", "init_skill": "文案策划", "init_money": 380},
    "陆景行": {"pair_id": "P4", "init_skill": "技术排障", "init_money": 500},
    "顾景舒": {"pair_id": "P4", "init_skill": "技术排障", "init_money": 500},
}


def _load_roster() -> tuple[dict, tuple[str, ...], dict, dict, dict]:
    employees: dict = {}
    pair_buckets: dict[str, list[str]] = {}
    role_to_name: dict[str, str] = {}
    name_to_role: dict[str, str] = {}
    with EMPLOYEES_CSV.open("r", encoding="utf-8", newline="") as f:
        for idx, row in enumerate(csv.DictReader(f)):
            name = row["name"]
            meta = _STATE_META[name]
            pair_id = meta["pair_id"]
            role_key = f"{ROLE_PREFIX}_{idx}"
            role_to_name[role_key] = name
            name_to_role[name] = role_key
            pair_buckets.setdefault(pair_id, []).append(name)
            tag = f"配对{chr(ord('A') + len(pair_buckets) - 1)}"
            employees[name] = {
                "gender": row["gender"],
                "pair_id": pair_id,
                "model_tag": tag,
                "init_skill": meta["init_skill"],
                "init_money": meta["init_money"],
            }
    pair_order = tuple(pair_buckets.keys())
    pair_members = {pid: tuple(members) for pid, members in pair_buckets.items()}
    for members in pair_members.values():
        if len(members) == 2:
            a, b = members
            employees[a]["partner"] = b
            employees[b]["partner"] = a
    return employees, pair_order, pair_members, role_to_name, name_to_role


EMPLOYEES, PAIR_ORDER, PAIR_MEMBERS, ROLE_TO_NAME, NAME_TO_ROLE = _load_roster()
EMPLOYEE_ORDER = list(EMPLOYEES.keys())
