# Incident dealer: each day deals 2~3 incidents, one fixed mirrored pair plus an optional extra.

import random

from catalog import EMPLOYEES, PAIR_MEMBERS, PAIR_ORDER
from scenarios import INCIDENT_POOL
from settings import SKILLS

_PAIR_SCHEDULE = (0, 1, 2, 3, 0, 1, 2)


def deal_day_incidents(day: int, seed: int = 202618) -> dict:
    order = list(PAIR_ORDER)
    random.Random(seed + 17).shuffle(order)
    a_idx = _PAIR_SCHEDULE[(day - 1) % len(_PAIR_SCHEDULE)]
    active_pair = order[a_idx]
    extra_pair = order[(a_idx + 1) % len(order)]

    rng = random.Random(seed + day * 997)
    has_third = rng.random() < 0.50
    extra_member = PAIR_MEMBERS[extra_pair][rng.randrange(2)] if has_third else None
    result = {}

    for pair_idx, pair_id in enumerate(PAIR_ORDER):
        male, female = PAIR_MEMBERS[pair_id]
        for member in (male, female):
            if pair_id != active_pair and member != extra_member:
                result[member] = None
                continue
            init_skill = EMPLOYEES[member]["init_skill"]
            weak_skills = [s for s in SKILLS if s != init_skill]
            chosen_skill = weak_skills[(day + pair_idx) % len(weak_skills)]
            pool = list(INCIDENT_POOL[chosen_skill])
            rng.shuffle(pool)
            pick = pool[0 if member == male else 1]
            result[member] = {
                "skill": chosen_skill,
                "title": pick["title"],
                "desc": pick["desc"],
                "resolved": False,
                "resolved_by": None,
                "failed_attempts": 0,
            }

    return result
