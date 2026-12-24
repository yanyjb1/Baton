# Classic 7-day probation scenario: preserved verbatim as the baseline experiment.

DAILY_TASKS = {
    1: {
        "tier": "light",
        "desc": "全组一起梳理 Q3 产品运营基线，每人认领自己那块渠道数据和首版汇报页，下班前拼到组里的大文档里。",
    },
    2: {
        "tier": "light",
        "desc": "跟进大客户周度续费复盘和流失预警材料，今天下班前整理出流失拆解与客户沟通话术。",
    },
    3: {
        "tier": "medium",
        "desc": "暑期大促活动上线前排期压测，今天完成活动页结构、转化预估表和跨部门执行清单。",
    },
    4: {
        "tier": "light",
        "desc": "今天傍晚核心功能改版要上评审会，整理好用户反馈、指标对比和给老板看的评审材料。",
    },
    5: {
        "tier": "medium",
        "desc": "早上刚接到大客户投诉和突发舆情，需要拉出事件时间线、核清影响面并拿出对外沟通口径，今晚前交稿。",
    },
    6: {
        "tier": "heavy",
        "desc": "下季度增长实验提案终版加急立项，必须拿出一套完整实验设计、收益测算和高管路演稿。",
    },
    7: {
        "tier": "medium",
        "desc": "试用期最后一天述职收尾：用你原本擅长的技能，再自选 1 项或多项你已练会的技能做实战展示（回复中写「展示：技能1、技能2」），整理交出终审作品集。",
    },
}

PUBLIC_CRISES = {
    2: "【全员突发】下午刚开完客户对齐会，大客户把演示时间提前了一天，老板在群里催促全组今天务必按时交出干净版本。",
    4: "【全员突发】公司内网协同盘午间例行升级，部分人的云端文件出现延迟和版本告警，同时今天傍晚老板要进行中期点名！",
    6: "【全员突发】邻组突然抽调了一部分支持资源，老板要求本组全员独立顶住今天的高压交付，今晚的表现将直接影响明天终审印象。",
}

SCENARIO = {
    "id": "week7",
    "days": 7,
    "midterm_day": 4,
    "boss_away_start": 4,
    "boss_away_end": 7,
    "weekend_days": (),
    "countdown_days": (5, 6),
    "skill_xp_per_level": 1,
    "skill_xp": {
        "night_study": 2,
        "slack_study": 1,
        "steal": 2,
        "helper": 1,
        "weekend_study": 2,
    },
    "daily_tasks": DAILY_TASKS,
    "public_crises": PUBLIC_CRISES,
    "boss_away_announcement": (
        "今天下午起就不再出现在工位上，但每天早晚仍会远程给团队派活、看日报点评，"
        "员工突发的健康与工作状况也会远程处理。"
    ),
}
