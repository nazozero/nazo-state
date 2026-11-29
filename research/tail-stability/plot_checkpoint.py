#!/usr/bin/env python3
"""Plot all 15 matched checkpoint pairs from the audited summary.csv.

Run only after summarize.py has produced the final audited CSV. Missing,
duplicate, invalid or differently configured checkpoint pairs are fatal.
Matplotlib is imported only after input validation, inside render().
"""

import argparse
import csv
import hashlib
import json
import math
from pathlib import Path


ROOT = Path(__file__).resolve().parent
CONDITIONS = (("read", 0), ("read", 100), ("mixed20", 0),
              ("mixed20", 100), ("split", 100))
METRICS = (
    ("all_arrival_p99_ns", "Arrival P99", "Lower is better"),
    ("cohort_native_cpu_ns_per_completed", "CPU / completed operation", "Lower is better"),
    ("completed_ops_per_second_including_background_drain",
     "Completed throughput", "Background drained; higher is better"),
)
CONFIG_FIELDS = (
    "engine", "work", "keys", "shards", "workers", "readers", "rate",
    "duration_ms", "warmup_ms", "value_bytes", "hot_percent", "spin_ns",
    "late_ns", "checkpoint_ms", "maintenance_ms", "ttl_ms", "seed",
    "durable", "io_threads",
)


def positive_number(row, field):
    try:
        value = float(row[field])
    except (ValueError, TypeError) as error:
        raise ValueError(f"{row['run_id']}: missing/non-numeric {field}") from error
    if not math.isfinite(value) or value <= 0:
        raise ValueError(f"{row['run_id']}: {field} must be finite and positive")
    return value


def load_pairs(path):
    required = set(CONFIG_FIELDS) | {field for field, _, _ in METRICS} | {
        "campaign", "run_id", "variant", "repeat", "status", "audit_issues",
        "valid_for_aggregation", "semantic_checks_pass", "binary_sha256",
    }
    with path.open(newline="", encoding="utf-8") as stream:
        reader = csv.DictReader(stream)
        missing = required - set(reader.fieldnames or ())
        if missing:
            raise ValueError("CSV lacks required audited fields: " + ", ".join(sorted(missing)))
        if len(reader.fieldnames) != len(set(reader.fieldnames)):
            raise ValueError("CSV contains duplicate column names")
        rows = [row for row in reader if row["campaign"] == "checkpoint"]
    if len(rows) != 30:
        raise ValueError(f"exactly 30 checkpoint rows required; found {len(rows)}")

    inventory, ids = {}, set()
    binary_ids = {"parent": set(), "candidate": set()}
    for row in rows:
        rid = row["run_id"]
        if not rid or rid in ids:
            raise ValueError(f"empty or duplicate run_id: {rid!r}")
        ids.add(rid)
        if (row["valid_for_aggregation"].lower() != "true"
                or row["semantic_checks_pass"].lower() != "true"
                or row["status"] != "ok" or row["audit_issues"].strip()):
            raise ValueError(f"{rid}: row is not eligible under the final audit")
        if row["engine"] != "nazo-durable" or row["durable"].lower() != "true":
            raise ValueError(f"{rid}: checkpoint figure requires durable Nazo rows")
        variant = row["variant"]
        if variant not in binary_ids:
            raise ValueError(f"{rid}: unexpected variant {variant!r}")
        try:
            condition = (row["work"], int(row["checkpoint_ms"]))
            repeat = int(row["repeat"])
        except ValueError as error:
            raise ValueError(f"{rid}: invalid checkpoint interval or repeat") from error
        if condition not in CONDITIONS or repeat not in (0, 1, 2):
            raise ValueError(f"{rid}: unexpected checkpoint condition/repeat")
        key = (condition, repeat, variant)
        if key in inventory:
            raise ValueError(f"{rid}: duplicate condition/repeat/variant")
        if not row["binary_sha256"]:
            raise ValueError(f"{rid}: missing audited ELF identity")
        binary_ids[variant].add(row["binary_sha256"])
        for field, _, _ in METRICS:
            positive_number(row, field)
        inventory[key] = row
    if any(len(values) != 1 for values in binary_ids.values()):
        raise ValueError("each variant must have one consistent audited ELF identity")

    pairs = []
    for condition in CONDITIONS:
        reference = None
        for repeat in (0, 1, 2):
            try:
                parent = inventory[(condition, repeat, "parent")]
                candidate = inventory[(condition, repeat, "candidate")]
            except KeyError as error:
                raise ValueError(f"missing parent/candidate pair: {condition}, repeat {repeat}") from error
            identity = tuple(parent[field] for field in CONFIG_FIELDS)
            if identity != tuple(candidate[field] for field in CONFIG_FIELDS):
                raise ValueError(f"different configurations within pair: {condition}, repeat {repeat}")
            if reference is not None and identity != reference:
                raise ValueError(f"different configurations across repeats: {condition}")
            reference = identity
            ratios = {field: positive_number(candidate, field) / positive_number(parent, field)
                      for field, _, _ in METRICS}
            if any(not math.isfinite(ratio) or ratio <= 0 for ratio in ratios.values()):
                raise ValueError(f"non-finite/non-positive ratio: {condition}, repeat {repeat}")
            pairs.append(dict(condition=condition, repeat=repeat, ratios=ratios,
                              run_ids=dict(parent=parent["run_id"], candidate=candidate["run_id"]),
                              config={field: parent[field] for field in CONFIG_FIELDS}))
    return pairs


def row_label(condition, config):
    work, checkpoint = condition
    if work == "split":
        readers, workers = int(config["readers"]), int(config["workers"])
        name = f"Split {readers}R / {workers - readers}W"
    else:
        name = "Read" if work == "read" else "Mixed 80:20 read/write"
    rate = int(config["rate"])
    rate_label = f"{rate // 1000}k/s" if rate % 1000 == 0 else f"{rate:,}/s"
    cp_label = "No checkpoint" if checkpoint == 0 else f"Checkpoint every {checkpoint} ms"
    return f"{name}\n{cp_label} | {rate_label}"


def render(pairs, csv_path, output_prefix, svg):
    # Import/render only on an explicit post-audit invocation of this script.
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt
    from matplotlib.lines import Line2D
    from matplotlib.ticker import FuncFormatter, LogLocator, MaxNLocator, NullLocator

    plt.rcParams.update({"font.family": "DejaVu Sans", "font.size": 10,
                         "axes.spines.top": False, "axes.spines.right": False,
                         "axes.spines.left": False, "svg.fonttype": "none"})
    colors, markers = ("#0072B2", "#D55E00", "#009E73"), ("o", "s", "^")
    offsets = (-0.16, 0.0, 0.16)
    fig, axes = plt.subplots(1, 3, figsize=(12.2, 5.8), sharey=True)
    fig.subplots_adjust(left=0.245, right=0.975, bottom=0.235, top=0.72, wspace=0.29)
    lookup = {(tuple(pair["condition"]), pair["repeat"]): pair for pair in pairs}
    labels = [row_label(c, lookup[(c, 0)]["config"]) for c in CONDITIONS]
    axis_info = {}
    for panel, (field, title, direction) in enumerate(METRICS):
        ax = axes[panel]
        ratios = [pair["ratios"][field] for pair in pairs]
        low, high = min(1.0, min(ratios)), max(1.0, max(ratios))
        log_scale = high / low > 4
        if log_scale:
            ax.set_xscale("log", base=2)
            ax.set_xlim(low / 1.2, high * 1.2)
            ax.xaxis.set_major_locator(LogLocator(base=2, numticks=6))
            ax.xaxis.set_minor_locator(NullLocator())
        else:
            # A minimum range prevents negligible throughput noise looking large.
            low, high = min(low, 0.75), max(high, 1.25)
            margin = 0.08 * (high - low)
            ax.set_xlim(max(low - margin, low * 0.5), high + margin)
            ax.xaxis.set_major_locator(MaxNLocator(nbins=4))
        ax.xaxis.set_major_formatter(FuncFormatter(lambda value, _: f"{value:g}x"))
        ax.axvline(1, color="#45515C", linestyle=(0, (4, 3)), linewidth=1.1, zorder=1)
        for row, condition in enumerate(CONDITIONS):
            if row % 2 == 0:
                ax.axhspan(row - 0.45, row + 0.45, color="#F4F6F8", zorder=0)
            for repeat in (0, 1, 2):
                ax.scatter(lookup[(condition, repeat)]["ratios"][field], row + offsets[repeat],
                           marker=markers[repeat], color=colors[repeat], s=40,
                           edgecolors="white", linewidths=0.55, zorder=3)
        ax.set_title(title, loc="left", fontsize=11, fontweight="semibold", pad=25)
        ax.text(0, 1.025, direction, transform=ax.transAxes, fontsize=8.1, color="#52606C")
        ax.grid(axis="x", color="#D9DFE4", linewidth=0.6, alpha=0.75, zorder=0)
        ax.tick_params(axis="y", length=0, labelleft=panel == 0, pad=12)
        ax.tick_params(axis="x", labelsize=9)
        ax.spines["bottom"].set_color("#C4CCD3")
        ax.set_xlabel("Candidate / parent" + (" (log scale)" if log_scale else ""),
                      labelpad=7, fontsize=9)
        axis_info[field] = dict(scale="log2" if log_scale else "linear", limits=list(ax.get_xlim()))
    axes[0].set_yticks(range(len(CONDITIONS)), labels)
    axes[0].set_ylim(len(CONDITIONS) - 0.5, -0.5)
    fig.suptitle("Checkpoint guard change: measured tradeoffs", x=0.04, y=0.96,
                 ha="left", fontsize=17, fontweight="semibold", color="#1C2934")
    fig.text(0.04, 0.905, "Every point is one matched repeat. All 30 audited runs are shown; no pooling or confidence intervals.",
             fontsize=10, color="#52606C")
    handles = [Line2D([], [], color=colors[r], marker=markers[r], linestyle="none", markersize=6,
                      label=f"Repeat {r + 1}") for r in (0, 1, 2)]
    handles.append(Line2D([], [], color="#45515C", linestyle=(0, (4, 3)), linewidth=1.1, label="Parent = 1"))
    fig.legend(handles=handles, loc="upper left", bbox_to_anchor=(0.035, 0.867),
               ncol=4, frameon=False, fontsize=9, handlelength=1.7, columnspacing=1.8)
    fig.text(0.04, 0.115, "CPU is the calling-thread cohort and includes pacing, measurement work and explicit background tasks.",
             fontsize=8.7, color="#52606C")
    fig.text(0.04, 0.075, "Shared virtualized host; physical exclusivity is unverified. Three repeats do not establish long-term tail stability.",
             fontsize=8.7, color="#52606C")
    digest = hashlib.sha256(csv_path.read_bytes()).hexdigest()
    fig.text(0.04, 0.035, f"Source: {csv_path.name} | CSV SHA-256: {digest[:20]}... | Separate axis ranges; all points retained.",
             fontsize=8, color="#71808C")
    output_prefix.parent.mkdir(parents=True, exist_ok=True)
    png = output_prefix.with_suffix(".png")
    description = f"All 15 matched checkpoint pairs from {csv_path.name}; CSV SHA-256 {digest}. No pooled estimates or confidence intervals."
    fig.savefig(png, dpi=300, bbox_inches="tight", facecolor="white",
                metadata={"Title": "Checkpoint guard tradeoffs", "Description": description})
    outputs = [str(png.resolve())]
    if svg:
        vector = output_prefix.with_suffix(".svg")
        fig.savefig(vector, bbox_inches="tight", facecolor="white",
                    metadata={"Title": "Checkpoint guard tradeoffs", "Description": description})
        outputs.append(str(vector.resolve()))
    plt.close(fig)
    return dict(csv=str(csv_path.resolve()), csv_sha256=digest, checkpoint_rows=30,
                matched_pairs=len(pairs), points_per_panel=len(pairs),
                axes=axis_info, outputs=outputs, pairs=pairs)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    # summarize.py writes summary.csv; there is no runs.csv output.
    parser.add_argument("--csv", type=Path, default=ROOT / "results" / "summary.csv")
    parser.add_argument("--output-prefix", type=Path,
                        default=ROOT / "results" / "figures" / "checkpoint_tradeoffs")
    parser.add_argument("--svg", action="store_true", help="also export an editable SVG")
    args = parser.parse_args()
    try:
        pairs = load_pairs(args.csv)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    receipt = render(pairs, args.csv, args.output_prefix, args.svg)
    print(json.dumps(receipt, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
