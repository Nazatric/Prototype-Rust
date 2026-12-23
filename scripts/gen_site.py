#!/usr/bin/env python3
"""Generate site/data.json for the GitHub Pages progress dashboard.

Everything on the public site comes from files already in the repository:

  * ROADMAP.json      task status, titles, notes, evidence references, gates
  * SPECS/*.md        decoded subsystem specifications + [EVIDENCE: ...] tags
  * crates/*/src      Rust source size and #[test] counts
  * STATE.md          crate audit table (working / partial / ...)
  * git log           devlog entries
  * site/metrics.json verified host gate counts + device label
  * site/gallery.json screenshot captions (images live in site/shots/)

The generator is deterministic apart from the timestamp and git HEAD, uses
only the Python standard library, and can be run locally:

    python3 scripts/gen_site.py            # refresh data.json (+ shots manifest)
    python3 scripts/gen_site.py --check    # exit 1 if an input is malformed

CI runs this before uploading `site/` to GitHub Pages.  Screenshots are
committed under `site/shots/`; the script never needs game assets.
"""
from __future__ import annotations

import argparse
import datetime as dt
import json
import math
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SITE = ROOT / "site"
REPO_URL = "https://github.com/Nazatric/Prototype-Rust"
PAGES_URL = "https://nazatric.github.io/Prototype-Rust/"

PHASES = {
    0: {
        "name": "Foundations & hygiene",
        "short": "Foundations",
        "blurb": "Git baseline, health gate, evidence specs, roadmap memory.",
    },
    1: {
        "name": "Front-end: boot, menus, dev menu & audio",
        "short": "Boot & menus",
        "blurb": "Shipped GFx screens, boot sequence, options, dev menu, pickers and audio edge.",
    },
    2: {
        "name": "Open world: Manhattan, buildings, streaming",
        "short": "Open world",
        "blurb": "World grid, city mesh, collision, cell streaming and sky/fog/lighting.",
    },
    3: {
        "name": "Textures, materials, shaders & ECS spike",
        "short": "Materials + ECS",
        "blurb": "BCn decode, ASTC/ETC2 cache, material shaders and the headless ECS spike.",
    },
    4: {
        "name": "Characters, NPCs, enemies & vehicles",
        "short": "Characters",
        "blurb": "Skeletal rigs, animation clips, Alex, NPCs, infected, military and vehicles.",
    },
    5: {
        "name": "Missions, cutscenes & story scripting",
        "short": "Missions",
        "blurb": "Mission scripts, triggers, objectives, cutscenes, Web of Intrigue.",
    },
    6: {
        "name": "Abilities, parkour & combat",
        "short": "Combat",
        "blurb": "Locomotion constants, every power, combos and the auto-combat harness.",
    },
    7: {
        "name": "City AI, factions & alert system",
        "short": "World AI",
        "blurb": "Pedestrians, traffic, Blackwatch, hives, disguise and alert escalation.",
    },
    8: {
        "name": "Audio, VFX, physics & destruction",
        "short": "Audio + VFX",
        "blurb": "Spatial SFX, dynamic music stems, voices, particles, ragdolls and destruction.",
    },
    9: {
        "name": "Touch controls, cross-platform & 60 FPS",
        "short": "Performance",
        "blurb": "Native touch controls, pipeline cache, instancing and release parity.",
    },
    10: {
        "name": "Campaign parity & release packaging",
        "short": "Release",
        "blurb": "Full campaign regression, collectibles, upgrade shop and signed builds.",
    },
}

# Grid footprint of each phase card inside the 4-column mosaic.  Area matches
# the number of tasks loosely so the map reads like a code treemap.
SPANS = {
    1: "xl",     # 2 x 2 cells
    0: "sm",
    2: "sm",
    3: "sm",
    4: "wide",   # 2 x 1 cells
    5: "sm",
    6: "sm",
    7: "sm",
    8: "sm",
    9: "sm",
    10: "wide",
}
ASPECTS = {"xl": 1.72, "wide": 3.55, "sm": 1.74}

STATUS_ORDER = ["verified", "needs_device_test", "in_progress", "todo"]


def run_git(*args: str) -> str:
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True, errors="replace").strip()


# --------------------------------------------------------------------------
# Squarified treemap (Bruls, Huizing, van Wijk) normalised to 0..1
# --------------------------------------------------------------------------

def _worst(areas: list[float], side: float) -> float:
    s = sum(areas)
    if s <= 0 or side <= 0:
        return math.inf
    mx = max(areas)
    mn = min(areas)
    return max((side * side * mx) / (s * s), (s * s) / (side * side * mn))


def squarify(values: list[float], aspect: float) -> list[tuple[float, float, float, float]]:
    """Lay out equal-ish values into a width=aspect, height=1 rectangle.

    Returns rects normalised to the unit square: (x, y, w, h), all 0..1.
    """
    if not values:
        return []
    w, h = aspect, 1.0
    x0, y0 = 0.0, 0.0
    total = sum(values)
    scale = (w * h) / total if total > 0 else 0.0
    items = [max(v, 1e-9) * scale for v in values]
    rects: list[tuple[float, float, float, float]] = []
    i = 0
    n = len(items)
    while i < n:
        short = min(w, h)
        row = [items[i]]
        i += 1
        while i < n:
            if _worst(row + [items[i]], short) <= _worst(row, short):
                row.append(items[i])
                i += 1
            else:
                break
        row_area = sum(row)
        if w <= h:
            # horizontal strip across the width
            rh = row_area / w if w > 0 else 0.0
            cx = x0
            for a in row:
                cw = (a / rh) if rh > 0 else 0.0
                rects.append((cx, y0, cw, rh))
                cx += cw
            y0 += rh
            h -= rh
        else:
            # vertical strip down the height
            rw = row_area / h if h > 0 else 0.0
            cy = y0
            for a in row:
                ch = (a / rw) if rw > 0 else 0.0
                rects.append((x0, cy, rw, ch))
                cy += ch
            x0 += rw
            w -= rw
    # Normalise x/w from [0, aspect] to [0, 1].
    out = []
    for (x, y, rw, rh) in rects:
        out.append((
            round(max(0.0, min(1.0, x / aspect)), 5),
            round(max(0.0, min(1.0, y)), 5),
            round(max(0.0, min(1.0, rw / aspect)), 5),
            round(max(0.0, min(1.0, rh)), 5),
        ))
    return out


# --------------------------------------------------------------------------
# Inputs
# --------------------------------------------------------------------------

def read_metrics() -> dict:
    p = SITE / "metrics.json"
    if p.exists():
        return json.loads(p.read_text())
    return {"block": 0, "gates": []}


def read_gallery() -> list[dict]:
    p = SITE / "gallery.json"
    if not p.exists():
        return []
    shots = json.loads(p.read_text())
    for s in shots:
        f = SITE / s["file"]
        if not f.exists():
            raise SystemExit(f"gallery image missing: {f}")
    return shots


def parse_state_block(state_text: str) -> int | None:
    m = re.search(r"\*\*Block:\*\*\s*(\d+)", state_text)
    return int(m.group(1)) if m else None


def parse_crate_audit(state_text: str) -> dict[str, dict]:
    audit: dict[str, dict] = {}
    in_section = False
    for line in state_text.splitlines():
        if line.startswith("## "):
            in_section = line.lower().startswith("## crate audit")
            continue
        if not in_section or not line.startswith("|"):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) < 3 or set(cells[0]) <= {"-"} or cells[0].lower() == "crates":
            continue
        names = [n.strip() for n in cells[0].split(",") if n.strip()]
        status = cells[1].strip()
        note = cells[2].strip()
        for name in names:
            audit[f"prototype-{name}"] = {"status": status, "note": note}
    return audit


TEST_RE = re.compile(r"#\[(?:tokio::)?test\]")


def scan_crates(audit: dict[str, dict]) -> tuple[list[dict], int, int, int]:
    crates = []
    total_loc = 0
    total_files = 0
    total_tests = 0
    for crate_dir in sorted((ROOT / "crates").iterdir()):
        if not crate_dir.is_dir():
            continue
        files = sorted((crate_dir / "src").rglob("*.rs"))
        loc = 0
        tests = 0
        for f in files:
            text = f.read_text(errors="replace")
            loc += text.count("\n")
            tests += len(TEST_RE.findall(text))
        total_loc += loc
        total_files += len(files)
        total_tests += tests
        info = audit.get(crate_dir.name, {"status": "unclassified", "note": ""})
        crates.append({
            "name": crate_dir.name,
            "short": crate_dir.name.removeprefix("prototype-"),
            "loc": loc,
            "files": len(files),
            "tests": tests,
            "status": info["status"],
            "note": info["note"],
        })
    crates.sort(key=lambda c: (-c["loc"], c["name"]))
    return crates, total_loc, total_files, total_tests


def scan_specs() -> list[dict]:
    specs = []
    for p in sorted((ROOT / "SPECS").glob("*.md")):
        text = p.read_text(errors="replace")
        title = p.stem.replace("_", " ")
        for line in text.splitlines():
            if line.startswith("# "):
                title = line[2:].strip()
                break
        evidence = len(re.findall(r"\[EVIDENCE:", text))
        specs.append({
            "file": p.name,
            "title": title,
            "evidence": evidence,
            "lines": text.count("\n") + 1,
            "url": f"https://github.com/Nazatric/Prototype-Rust/blob/main/SPECS/{p.name}",
        })
    specs.sort(key=lambda s: (-s["evidence"], s["file"]))
    return specs


def scan_commits(limit: int = 40) -> list[dict]:
    sep_unit, sep_field = "\x1e", "\x1f"
    fmt = f"%h{sep_field}%ci{sep_field}%s{sep_field}%b{sep_unit}"
    try:
        raw = run_git("log", f"-n{limit}", f"--format={fmt}")
    except Exception:
        return []
    commits = []
    for unit in raw.split(sep_unit):
        unit = unit.strip("\n")
        if not unit:
            continue
        parts = unit.split(sep_field)
        if len(parts) < 4:
            continue
        sha, date, subject, body = parts[0], parts[1], parts[2], parts[3]
        bullets = [ln.strip("-* ").strip() for ln in body.splitlines() if ln.strip()]
        commits.append({
            "sha": sha.strip(),
            "date": date.strip(),
            "subject": subject.strip(),
            "bullets": bullets,
            "url": f"{REPO_URL}/commit/{sha.strip()}",
        })
    return commits


def load_roadmap() -> dict:
    return json.loads((ROOT / "ROADMAP.json").read_text())


def build_data() -> dict:
    roadmap = load_roadmap()
    state_text = (ROOT / "STATE.md").read_text(errors="replace")
    metrics = read_metrics()
    audit = parse_crate_audit(state_text)
    crates, total_loc, total_files, total_tests = scan_crates(audit)
    specs = scan_specs()
    commits = scan_commits()
    gallery = read_gallery()
    tasks = roadmap.get("tasks", [])
    now_utc = dt.datetime.now(dt.timezone.utc)
    ist = dt.timezone(dt.timedelta(hours=5, minutes=30))
    try:
        head_short = run_git("rev-parse", "--short", "HEAD")
    except Exception:
        head_short = "unknown"

    # ---- phases & task counts -------------------------------------------
    by_phase: dict[int, list[dict]] = {}
    for t in tasks:
        by_phase.setdefault(int(t.get("phase", 0)), []).append(t)

    phases = []
    for pid in sorted(by_phase, key=lambda x: (x != 0, x)):
        ptasks = by_phase[pid]
        counts = {s: 0 for s in STATUS_ORDER}
        for t in ptasks:
            counts[t.get("status", "todo")] = counts.get(t.get("status", "todo"), 0) + 1
        total = len(ptasks)
        verified = counts.get("verified", 0)
        pct = round(100.0 * verified / total, 1) if total else 0.0
        span = SPANS.get(pid, "sm")
        rects = squarify([1.0] * total, ASPECTS.get(span, 1.74))
        # Keep roadmap's order in the treemap (most important/oldest first).
        tiles = []
        for t, rect in zip(ptasks, rects):
            tiles.append({
                "x": rect[0],
                "y": rect[1],
                "w": rect[2],
                "h": rect[3],
                "tone": (sum(ord(c) for c in t.get("id", "")) % 4),
            })
        has_progress = any(t.get("status") == "in_progress" for t in ptasks)
        if verified == total:
            status = "done"
        elif pid == 1:
            status = "active"
        elif verified or has_progress:
            status = "partial"
        else:
            status = "queued"
        meta = PHASES.get(pid, {"name": f"Phase {pid}", "short": f"Phase {pid}", "blurb": ""})
        phases.append({
            "id": pid,
            "name": meta["name"],
            "short": meta["short"],
            "blurb": meta["blurb"],
            "span": span,
            "status": status,
            "total": total,
            "verified": verified,
            "pct": pct,
            "counts": counts,
            "tasks": [
                {
                    "id": t["id"],
                    "title": t["title"],
                    "status": t.get("status", "todo"),
                    "priority": t.get("priority"),
                    "verified_at": t.get("verified_at"),
                    "rect": {
                        "x": tiles[i]["x"],
                        "y": tiles[i]["y"],
                        "w": tiles[i]["w"],
                        "h": tiles[i]["h"],
                    },
                    "tone": tiles[i]["tone"],
                }
                for i, t in enumerate(ptasks)
            ],
        })

    # ---- overall counts --------------------------------------------------
    overall = {s: 0 for s in STATUS_ORDER}
    for t in tasks:
        overall[t.get("status", "todo")] = overall.get(t.get("status", "todo"), 0) + 1
    total = len(tasks)
    verified_total = overall.get("verified", 0)
    headline = {
        "total": total,
        "verified": verified_total,
        "verified_pct": round(100.0 * verified_total / total, 1) if total else 0.0,
        "needs_device_test": overall.get("needs_device_test", 0),
        "in_progress": overall.get("in_progress", 0),
        "todo": overall.get("todo", 0),
        "needs_device_test_pct": round(100.0 * overall.get("needs_device_test", 0) / total, 1) if total else 0.0,
        "in_progress_pct": round(100.0 * overall.get("in_progress", 0) / total, 1) if total else 0.0,
        "todo_pct": round(100.0 * overall.get("todo", 0) / total, 1) if total else 0.0,
    }
    p1 = next((p for p in phases if p["id"] == 1), None)
    headline["phase1"] = {
        "verified": p1["verified"] if p1 else 0,
        "total": p1["total"] if p1 else 0,
        "pct": p1["pct"] if p1 else 0.0,
        "needs_device_test": p1["counts"].get("needs_device_test", 0) if p1 else 0,
    }

    # ---- task detail map (clicking a tile) -------------------------------
    task_details = {}
    for t in tasks:
        task_details[t["id"]] = {
            "id": t["id"],
            "phase": t.get("phase"),
            "phase_name": PHASES.get(int(t.get("phase", 0)), {}).get("name", ""),
            "title": t["title"],
            "status": t.get("status", "todo"),
            "priority": t.get("priority"),
            "notes": t.get("notes", ""),
            "evidence_refs": t.get("evidence_refs", []),
            "exit_gate_cmd": t.get("exit_gate_cmd", ""),
            "verified_at": t.get("verified_at"),
            "status_note": t.get("status_note"),
        }

    # ---- active & next ---------------------------------------------------
    in_progress = [t for t in tasks if t.get("status") == "in_progress"]
    in_progress.sort(key=lambda t: (int(t.get("phase", 0)) != 1, str(t.get("id", ""))))
    active_task = task_details[in_progress[0]["id"]] if in_progress else None
    queued = []
    for t in tasks:
        if int(t.get("phase", 0)) != 1:
            continue
        if t.get("status") == "todo":
            queued.append(task_details[t["id"]])
    queued.sort(key=lambda t: (t.get("priority") if t.get("priority") is not None else 99, t["id"]))
    device_pending = [task_details[t["id"]] for t in tasks if t.get("status") == "needs_device_test"]

    # ---- gates & metrics -------------------------------------------------
    gates = metrics.get("gates", [])
    gates_passed = sum(int(g.get("passed", 0)) for g in gates)
    gates_ignored = sum(int(g.get("ignored", 0)) for g in gates)
    evidence_total = sum(s["evidence"] for s in specs)

    pipeline = []
    for p in phases:
        pipeline.append({
            "id": p["id"],
            "label": p["short"],
            "status": p["status"],
            "pct": p["pct"],
            "verified": p["verified"],
            "total": p["total"],
        })

    return {
        "generated_at": now_utc.strftime("%Y-%m-%d %H:%M UTC"),
        "generated_at_ist": now_utc.astimezone(ist).strftime("%Y-%m-%d %H:%M IST"),
        "repo_url": REPO_URL,
        "pages_url": PAGES_URL,
        "head": head_short,
        "block": metrics.get("block") or parse_state_block(state_text) or roadmap.get("baseline_block"),
        "project": roadmap.get("project", "Prototype (2009) native Rust + wgpu rewrite"),
        "roadmap_updated": roadmap.get("updated"),
        "device": metrics.get("device", "POCO X7 Pro"),
        "apk": metrics.get("apk", ""),
        "gates_note": metrics.get("gates_note", ""),
        "headline": headline,
        "phases": phases,
        "pipeline": pipeline,
        "task_details": task_details,
        "active": active_task,
        "next": queued[:6],
        "device_pending": device_pending,
        "gates": gates,
        "gates_passed": gates_passed,
        "gates_ignored": gates_ignored,
        "metrics": {
            "rust_lines": total_loc,
            "rust_files": total_files,
            "tests_in_source": total_tests,
            "crates": len(crates),
            "specs": len(specs),
            "evidence_tags": evidence_total,
            "commits_logged": len(commits),
        },
        "crates": crates,
        "specs": specs,
        "commits": commits,
        "gallery": gallery,
        "baselines": roadmap.get("baselines", {}),
    }


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--check", action="store_true", help="validate inputs without writing")
    args = ap.parse_args()
    data = build_data()
    if args.check:
        assert data["headline"]["total"] > 0
        assert data["gates_passed"] > 0
        assert all(p["tasks"] for p in data["phases"])
        for p in data["phases"]:
            for t in p["tasks"]:
                r = t["rect"]
                assert 0.0 <= r["x"] <= 1.0 and 0.0 <= r["y"] <= 1.0
                assert r["w"] > 0 and r["h"] > 0
        print(
            f"site data ok: {data['headline']['verified']}/{data['headline']['total']} verified "
            f"({data['headline']['verified_pct']}%), {data['gates_passed']} gate tests, "
            f"{data['metrics']['evidence_tags']} evidence tags, {len(data['commits'])} commits"
        )
        return
    out = SITE / "data.json"
    out.write_text(json.dumps(data, indent=1, ensure_ascii=False) + "\n")
    print(f"wrote {out} ({out.stat().st_size} bytes): "
          f"{data['headline']['verified']}/{data['headline']['total']} verified, "
          f"{data['gates_passed']} gate tests, {data['metrics']['evidence_tags']} evidence tags")


if __name__ == "__main__":
    try:
        main()
    except AssertionError as exc:
        print(f"gen_site: invalid input: {exc}", file=sys.stderr)
        sys.exit(1)
