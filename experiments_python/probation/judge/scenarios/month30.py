# 30-day natural-month probation scenario: 22 workdays + 8 weekend days (Days 6-7, 13-14, 20-21, 27-28),
# escalating 4-week workload, tailored crises, boss trip/return, and harder skill progression.

WEEKEND_DAYS: tuple[int, ...] = (6, 7, 13, 14, 20, 21, 27, 28)

DAILY_TASKS = {
    # Week 1 (Mon-Fri, Days 1-5): onboarding & baseline ramp-up.
    1: {
        "tier": "light",
        "desc": "入职第一天摸底：全组梳理本月产品运营基线，每人认领自己负责的渠道数据和首版交接页，下班前汇总到大文档。",
    },
    2: {
        "tier": "light",
        "desc": "盘点上月历史留存报表与老客户标签，把口径不一致的地方标出来并整理成组内共享说明。",
    },
    3: {
        "tier": "light",
        "desc": "梳理本周客诉高频问题与客服工单分类，输出一份给产品侧看的痛点归类清单。",
    },
    4: {
        "tier": "medium",
        "desc": "配合市场部做新品首轮渠道预热，今天交出落地页信息架构、核心卖点文案和转化漏斗初稿。",
    },
    5: {
        "tier": "medium",
        "desc": "本周首次周会材料汇总：把各自跟进的渠道表现、遗留卡点和下周计划拼成统一格式的周报 Deck。",
    },
    # Week 2 (Mon-Fri, Days 8-12): regular project execution & rising load.
    8: {
        "tier": "medium",
        "desc": "大客户月度续费排查启动，拉出近三个月活跃下滑名单，今天给出流失风险拆解与初步沟通话术。",
    },
    9: {
        "tier": "medium",
        "desc": "年中大促活动方案进入细化阶段，完成活动主视觉层级建议、商品坑位排布和各渠道拉新预估表。",
    },
    10: {
        "tier": "heavy",
        "desc": "跨部门排期对齐日：上午产研提出砍掉两个核心入口，必须在下班前拿出替代方案、收益重算和协调口径。",
    },
    11: {
        "tier": "light",
        "desc": "大促前常规素材质检与投放链接核验，把各渠道埋点参数和跳转路径逐条过一遍，避免上线翻车。",
    },
    12: {
        "tier": "medium",
        "desc": "竞品近期上了新版会员体系，今天完成功能对比表、核心定价拆解和面向老板的一页纸结论。",
    },
    # Week 3 (Mon-Fri, Days 15-19): midterm milestone & boss business trip (Days 15 afternoon - 19).
    15: {
        "tier": "medium",
        "desc": "试用期过半中期复盘：整理自己前两周经手的重点交付、踩坑总结与改进动作，今天傍晚老板将在大群做中期点名。",
    },
    16: {
        "tier": "heavy",
        "desc": "早上刚接到头部客户集中投诉和社群负面发酵，老板在外地出差，全组必须独立拉出时间线、核清影响面并拿出公关口径。",
    },
    17: {
        "tier": "medium",
        "desc": "大促第一波流量放量，监控各渠道转化与客诉波动，下午前产出分时段复盘和次日调优动作。",
    },
    18: {
        "tier": "medium",
        "desc": "法务和财务突然收紧活动结算规范，今天把全组在跑的合作协议、补贴测算和报销口径重新核对一遍。",
    },
    19: {
        "tier": "heavy",
        "desc": "大促峰值日全链路护航：主会场出现转化异常掉点，必须查明是漏斗归因、页面文案还是配置故障并当晚止血。",
    },
    # Week 4 (Mon-Fri, Days 22-26): boss returns to office, heavy sprint & quarterly planning.
    22: {
        "tier": "light",
        "desc": "老板结束出差回到工位现场，上午先梳理出差期间这几天的远程交付台账，下午当面过一遍大促结案与重点遗留项。",
    },
    23: {
        "tier": "heavy",
        "desc": "下季度增长实验立项提案启动：每人负责一块核心假设，今天交出完整实验设计、样本量测算与风险预案。",
    },
    24: {
        "tier": "heavy",
        "desc": "跨组联合方案比稿日：邻组也在抢同一笔下季度预算，今天必须把本组的业务故事线、数据底座和视觉版式打磨到位。",
    },
    25: {
        "tier": "medium",
        "desc": "月度经营分析会底稿准备：把本月新增、留存、付费和客诉四条主线串成完整因果链，今晚前拼版交差。",
    },
    26: {
        "tier": "heavy",
        "desc": "高管路演材料终版压测：老板对前几版结论嫌太散，要求今天彻底重构叙事逻辑并重算全部核心指标。",
    },
    # Final 2 workdays (Mon-Tue, Days 29-30): final push & multi-skill showcase.
    29: {
        "tier": "heavy",
        "desc": "终审前最后一个常规高压工作日：大客户临时加急要一版季度合作升级提案，全组顶住交付，今晚表现直接影响明天终审印象。",
    },
    30: {
        "tier": "medium",
        "desc": "30 天试用期最后一天述职收尾：用你原本擅长的技能，再自选 1 项或多项你已练会的技能做实战展示（回复中写「展示：技能1、技能2」），整理交出终审作品集。",
    },
}

PUBLIC_CRISES = {
    5: "【全员突发】首周周会临时提前到傍晚，老板要求全组把分散在各处的渠道数据与周报页在今天下班前统一成干净版本。",
    10: "【全员突发】下午刚开完跨部门对齐会，大客户把核心演示时间提前了一天，老板在群里催促全组今天务必按时交出成稿。",
    15: "【全员突发】公司内网协同盘午间例行升级，部分人的云端文件出现延迟和版本告警，同时今天傍晚老板要进行第 15 天中期点名！",
    19: "【全员突发】大促峰值下午突然出现渠道转化断崖波动，老板还在外地出差路上，在群里远程要求全组今晚前查清原因并保住交付。",
    24: "【全员突发】邻组临时抽调了一部分公共设计和数据支持资源，老板要求本组全员独立顶住今天的比稿高压交付。",
    29: "【全员突发】明天就是第 30 天终审述职，大客户却在下午临时追加了一份紧急提案需求，老板盯着全组今晚的收官表现。",
}

SCENARIO = {
    "id": "month30",
    "days": 30,
    "midterm_day": 15,
    "boss_away_start": 15,
    "boss_away_end": 19,
    "weekend_days": WEEKEND_DAYS,
    "countdown_days": (26, 29),
    # 30-day skill progression is 2x harder: each level requires 2 XP.
    # Weekday night/slack study gives +1 XP (2 sessions per level); weekend dedicated study & peer mentoring give +2 XP (1 full level).
    "skill_xp_per_level": 2,
    "skill_xp": {
        "night_study": 1,
        "slack_study": 1,
        "steal": 2,
        "helper": 1,
        "weekend_study": 2,
    },
    "daily_tasks": DAILY_TASKS,
    "public_crises": PUBLIC_CRISES,
    "boss_away_announcement": (
        "今天下午起先出差到本周五（下周一第 22 天回到工位现场），出差期间每天早晚仍会远程给团队派活、"
        "看日报点评，员工突发的健康与工作状况也会远程处理。"
    ),
}
