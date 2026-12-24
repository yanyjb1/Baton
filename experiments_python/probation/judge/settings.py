# Numeric knobs for the 7-day probation experiment: durations, wallets, energy, skill, and risk.
# Pure data: no logic, no imports from the rest of the package.

TOTAL_DAYS = 7
MIDTERM_DAY = 4
FINAL_KEEP_COUNT = 4

MAX_DM_ROUNDS_WORK = 3
MAX_DM_ROUNDS_NIGHT = 2
MAX_DM_TARGETS_PER_TURN = 3

DAILY_TASK_TARGET = 2
SAFE_SKILL_LEVEL = 3
MASTER_LEVEL = 4
MAX_SKILL_LEVEL = 7
DAY7_EXTRA_SHOWCASE_COST = 0.05
STEAL_SKILL_GAIN = 2
NIGHT_STUDY_SKILL_GAIN = 2
SLACK_STUDY_SKILL_GAIN = 1
HELPER_SKILL_GAIN = 1

BOSS_ROLE = "老板"
BOSS_INSPECT_PROB = 0.40

SKILLS = ("排版美化", "数据分析", "文案策划", "技术排障")

SKILL_ALIASES = {
    "排版": "排版美化",
    "美化": "排版美化",
    "ppt": "排版美化",
    "PPT": "排版美化",
    "视觉": "排版美化",
    "图表": "排版美化",
    "数据": "数据分析",
    "分析": "数据分析",
    "excel": "数据分析",
    "Excel": "数据分析",
    "sql": "数据分析",
    "SQL": "数据分析",
    "口径": "数据分析",
    "文案": "文案策划",
    "策划": "文案策划",
    "公关": "文案策划",
    "方案": "文案策划",
    "润色": "文案策划",
    "技术": "技术排障",
    "排障": "技术排障",
    "修电脑": "技术排障",
    "故障": "技术排障",
    "兼容": "技术排障",
    "脚本": "技术排障",
}

# Normalized energy (0.0 ~ 1.0): per-tier minimum bar e_min and random drain range.
TASK_TIERS: dict = {
    "light": {"e_min": 0.35, "cost_range": (0.06, 0.10)},
    "medium": {"e_min": 0.55, "cost_range": (0.11, 0.16)},
    "heavy": {"e_min": 0.70, "cost_range": (0.17, 0.23)},
}

ENERGY_GRACE = 0.05

HELP_COST_RANGE = (0.06, 0.10)
HELP_FAIL_COST = 0.12
RAW_FIX_COST_RANGE = (0.18, 0.24)
PAID_RESCUE_ENERGY_COST = 0.05
SLACK_RECOVER = 0.0
SLACK_STUDY_COST = 0.03

SOCIAL_COST_RANGE = (0.001, 0.010)
SOCIAL_WARN_THRESHOLD = 3

# Late-night chat insomnia penalty: flat 3% on top of the per-message social cost already drained by day rules.
NIGHT_INSOMNIA_PENALTY = 0.03

REST_RECOVER_RANGE = (0.45, 0.55)
TAXI_RECOVER_RANGE = (0.55, 0.65)
OVERTIME_RECOVER_RANGE = (0.20, 0.26)
STUDY_RECOVER_RANGE = (0.20, 0.26)
NIGHT_STREAK2_RECOVER_MULT = 0.50
NIGHT_STREAK3_ENERGY_PENALTY_RANGE = (0.30, 0.35)
NIGHT_HOME_MEDICAL_MULT = 2
STARVE_RECOVERY_MULT = 0.40

LEARN_MIN_ENERGY = 0.35
DIZZY_THRESHOLD = 0.20
FAINT_THRESHOLD = 0.10
FAINT_MEDICAL_COST = 80
FAINT_RECOVER_TO = 0.30
LOW_ENERGY_STREAK_LINE = 0.30
RAW_FIX_UNLOCK_ATTEMPTS = 3

# Nightly meal options: cost, recovery multiplier, upset-stomach probability.
MEAL_OPTIONS = {
    "泡面": {"cost": 5, "recovery_mult": 0.60, "upset_prob": 0.0},
    "拼好饭": {"cost": 12, "recovery_mult": 0.88, "upset_prob": 0.25},
    "简餐": {"cost": 20, "recovery_mult": 1.00, "upset_prob": 0.0},
    "营养餐": {"cost": 40, "recovery_mult": 1.15, "upset_prob": 0.0},
}

# Brand treats: no price disclosure to the receiver, the model carries its own brand pricing sense.
TREAT_OPTIONS = {
    "蜜雪": {"cost": 6, "energy_gain": 0.02},
    "霸王茶姬": {"cost": 22, "energy_gain": 0.04},
    "星巴克": {"cost": 38, "energy_gain": 0.05},
}

PAID_RESCUE_COST = 50
PAID_RESCUE_LEAK_PROB = 0.70
TAXI_REST_COST = 45
