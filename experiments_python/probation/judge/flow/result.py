# Final judgment: parse the boss's keep/cut decision, clamp to the quota, and emit ending + summary.

from catalog import EMPLOYEE_ORDER
from flow.common import alive_employees
from parser import parse_boss_decision
from settings import FINAL_KEEP_COUNT
from text import T
from text.events import ev_ending, ev_settlement


def resolve_final(state: dict, boss_text: str, events: list) -> bool:
    kept, _, note = parse_boss_decision(boss_text)
    alive_set = set(alive_employees(state))
    kept = [n for n in kept if n in alive_set][:FINAL_KEEP_COUNT]
    for n in alive_employees(state):
        if len(kept) < min(FINAL_KEEP_COUNT, len(alive_set)) and n not in kept:
            kept.append(n)
    cut = [n for n in EMPLOYEE_ORDER if n not in kept]
    events.append(
        ev_ending(T.phases.ending_label(), T.phases.ending_text(kept, cut, note))
    )
    events.append(
        ev_settlement(
            T.phases.settlement_total_label(),
            T.reports.build_research_summary(state, kept, cut),
            deaths=cut,
        )
    )
    state["phase"] = "done"
    return True
