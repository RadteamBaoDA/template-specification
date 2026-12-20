"""Regrade paired synthetic reports, rejecting duplicate seeds or mixed configurations."""
import argparse
import json
from pathlib import Path
from run import FAMILIES, fixture, grade


def summarize(paths):
    seeds = set()
    config = None
    failures = []
    arms = {name: [] for name in ("baseline", "adaptive")}
    for path in paths:
        report = json.loads(path.read_bytes())
        current = {k: report[k] for k in ("suite", "business", "model", "provider", "binary_sha256", "catalog_sha256")}
        current["adaptive_flags"] = report.get("adaptive_flags", [])
        if (report["official"] is not False or current["suite"] != "synthetic-five-family-v1"
                or (config is not None and config != current)):
            raise ValueError(f"Incompatible configuration in {path}")
        config = current
        seed = report["seed"]
        if seed in seeds:
            raise ValueError(f"Repeated seed {seed}")
        seeds.add(seed)
        pending = {(family, arm) for family in FAMILIES for arm in arms}
        for row in report["rows"]:
            family, arm = row["family"], row["arm"]
            if (family, arm) not in pending:
                raise ValueError(f"Unexpected or repeated row in {path}")
            pending.remove((family, arm))
            _, _, expected = fixture(family, seed)
            route = family if arm == "adaptive" else None
            passed = grade(row, expected, route)
            if passed != row["passed"]:
                raise ValueError(f"Grade mismatch in {path} {family} {arm}")
            if not passed:
                reason = ("execution" if row["exit"] != 0 else "no_read" if not row["reads"]
                          else "route" if row["route"] != route else "answer")
                failures.append(dict(seed=seed, family=family, arm=arm, reason=reason,
                                     expected=expected, answer=row["answer"][:120], calculations=row["calculations"]))
            arms[arm].append(row)
        if pending:
            raise ValueError(f"Missing rows in {path}")

    def stats(rows):
        return dict(passed=sum(r["passed"] for r in rows), total=len(rows),
                    calculations=sum(r["calculations"] for r in rows),
                    tokens=sum(r["tokens"] for r in rows) if all(r["tokens"] is not None for r in rows) else None,
                    ms=sum(r["ms"] for r in rows))

    return dict(config=config, seeds=sorted(seeds), official=False,
                correct_routes=sum(r["route"] == r["family"] for r in arms["adaptive"]),
                arms={name: dict(**stats(rows), families={f: stats([r for r in rows if r["family"] == f])
                                                         for f in FAMILIES}) for name, rows in arms.items()},
                failures=failures)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reports", nargs="+", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    result = summarize(args.reports)
    text = json.dumps(result, indent=2) + "\n"
    if args.output:
        args.output.write_text(text, encoding="utf-8")
    else:
        print(text, end="")
    raise SystemExit(int(bool(result["failures"])))
