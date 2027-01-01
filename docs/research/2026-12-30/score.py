"""Read an anonymized two-week trial CSV. Never edits the source file."""
from collections import Counter
import csv
from fractions import Fraction
from pathlib import Path
from statistics import median
import sys

ORDER = ("AX-BY", "BX-AY", "AY-BX", "BY-AX")
SLOTS = {f"{prefix}{i+1:02}": (group, ORDER[i % 4])
         for prefix, group, count in (("C", "核心", 8), ("N", "相邻", 4))
         for i in range(count)}
TIME = ["主动秒", "等待秒", "准备秒"]
FLAGS = ["A合格", "B合格", "B严重事件", "自主复用"]
COLUMNS = ["代号", "组别", "顺序", "状态", "基线方法"] + [
    tool + key for key in TIME for tool in "AB"] + FLAGS + ["主要返工", "观察备注"]


def read_rows(path):
    with Path(path).open(encoding="utf-8-sig", newline="") as f:
        rows = csv.DictReader(f)
        if rows.fieldnames != COLUMNS:
            raise ValueError("请保留原表头和列顺序")
        entries = list(rows)
    if len(entries) != len(SLOTS) or {r["代号"] for r in entries} != set(SLOTS):
        raise ValueError("请保留 12 个不重复的预设代号，退出者保留空位并标记退出")
    return entries


def score(entries):
    statuses = Counter()
    paired = []
    serious = 0
    repeat = 0
    adjacent = Counter()
    for row in entries:
        uid = row["代号"]
        if None in row or None in row.values():
            raise ValueError(f"{uid} 列数不符")
        r = {k: v.strip() for k, v in row.items()}
        state = r["状态"] or "待采集"
        core = r["组别"] == "核心"
        if (r["组别"], r["顺序"]) != SLOTS[uid]:
            raise ValueError(f"{uid} 分组或顺序与预设不符")
        if state not in ("待采集", "完成", "失败", "退出"):
            raise ValueError(f"{uid} 状态无效")
        for flag in FLAGS:
            if r[flag] not in ("", "0", "1"):
                raise ValueError(f"{uid} 的{flag}请用 0 或 1")
        serious += int(r["B严重事件"] == "1")
        (statuses if core else adjacent)[state] += 1
        if not core or state != "完成":
            continue
        if not r["基线方法"] or any(not r[k] for k in FLAGS):
            raise ValueError(f"{uid} 需补齐基线方法及四个标记")
        repeat += int(r["自主复用"])
        values = []
        for tool in "AB":
            t = [r[tool + key] for key in TIME]
            if any(not x.isdecimal() for x in t) or int(t[0]) < 1:
                raise ValueError(f"{uid} 秒数须为非负整数，主动秒必须大于 0")
            active, waiting, setup = map(int, t)
            values.append((active, active + waiting, active + waiting + setup))
        if r["A合格"] == r["B合格"] == "1":
            paired.append([Fraction(a - b, a) for a, b in zip(*values)])
    medians = [median(series) for series in zip(*paired)]
    if serious:
        outcome = "暂停试用，先调查严重事件"
    elif statuses["待采集"]:
        outcome = "等待数据，暂不判断"
    elif len(paired) < 8:
        outcome = "没有 8 对合格交付，先查退出、失败和质量差异"
    elif repeat < 5 or medians[0] < Fraction(1, 4):
        outcome = "未达到预设条件，按主要返工原因收窄试验"
    elif any(x < 0 for x in medians[1:]):
        outcome = "主指标达标，但总耗时或首次使用变慢，先查等待与迁移"
    else:
        outcome = "达到本轮小样本门槛，可进入下一轮验证"
    return statuses, adjacent, serious, len(paired), repeat, medians, outcome


def report(entries):
    core, adjacent, serious, n, repeat, medians, decision = score(entries)
    print("核心组", dict(core), "相邻组（仅观察）", dict(adjacent))
    print(f"合格配对 {n}/8　全部受试者严重事件标记 {serious} 人")
    if core["完成"]:
        print(f"已确认自主复用 {repeat}/8（仅计已完成配对流程者）")
    for label, value in zip(("主动耗时", "含等待", "含等待及准备"), medians):
        print(f"{label}中位降幅 {float(value):.1%}（合格配对 n={n}）")
    print(decision)


if __name__ == "__main__":
    try:
        report(read_rows(sys.argv[1] if len(sys.argv) > 1 else Path(__file__).with_name("pilot.csv")))
    except (OSError, ValueError, csv.Error) as exc:
        raise SystemExit(f"请检查输入。{exc}") from exc
