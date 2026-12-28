#!/usr/bin/env python3
"""Measure a discharging Linux battery and optionally an existing process tree."""
import argparse
import csv
import os
from pathlib import Path
import statistics
import time

PROC = Path("/proc")
TICKS = os.sysconf("SC_CLK_TCK")


def battery_sample(battery):
    if (battery / "status").read_text().strip() != "Discharging":
        raise RuntimeError("Батарея не разряжается. Серия недействительна.")
    return tuple(int((battery / key).read_text()) for key in ("power_now", "energy_now"))


def stat(pid):
    fields = (PROC / str(pid) / "stat").read_text().rsplit(")", 1)[1].split()
    if fields[0] == "Z":
        raise ProcessLookupError
    return int(fields[1]), int(fields[19]), int(fields[11]) + int(fields[12])


def counters(path, keys):
    rows = (line.split() for line in path.read_text().splitlines())
    return sum(int(row[1]) for row in rows if row and row[0] in keys)


def process_sample(root, start):
    children, states = {}, {}
    for entry in PROC.iterdir():
        if not entry.name.isdecimal():
            continue
        pid = int(entry.name)
        try:
            parent, born, ticks = stat(pid)
        except (OSError, ValueError, UnicodeError):
            continue
        children.setdefault(parent, []).append(pid)
        states[pid] = born, ticks
    if root not in states or states[root][0] != start:
        raise RuntimeError("Исходный процесс завершился или сменился.")
    stack, metrics, pss, incomplete = [root], {}, 0, 0
    while stack:
        pid = stack.pop()
        stack.extend(children.get(pid, []))
        path = PROC / str(pid)
        born, ticks = states[pid]
        metrics[pid, born, "cpu"] = ticks
        try:
            pss += counters(path / "smaps_rollup", {"Pss:"})
            for key in ("read_bytes", "write_bytes"):
                metrics[pid, born, key] = counters(path / "io", {key + ":"})
            for task in (path / "task").iterdir():
                metrics[pid, born, "switch", task.name] = counters(
                    task / "status", {"voluntary_ctxt_switches:", "nonvoluntary_ctxt_switches:"})
        except (OSError, UnicodeError):
            incomplete += 1
    return metrics, pss, incomplete


def delta(current, previous, key):
    return sum(max(0, v - previous.get(k, v)) for k, v in current.items() if k[2] == key)


def measure(battery, pid, seconds, period, output):
    born = stat(pid)[1] if pid else None
    samples = []
    previous = {}
    start = time.monotonic()
    writer = csv.writer(output)
    writer.writerow(["seconds", "power_uW", "energy_uWh", "cpu_seconds_delta",
                     "pss_KiB", "read_bytes_delta", "write_bytes_delta",
                     "thread_switches_delta", "incomplete_processes"])
    for i in range(seconds // period + 1):
        time.sleep(max(0, start + i * period - time.monotonic()))
        elapsed = time.monotonic() - start
        if elapsed - i * period > period:
            raise RuntimeError("Пропущен интервал измерения. Повторите серию.")
        power, energy = battery_sample(battery)
        samples.append((elapsed, power, energy))
        stats = [""] * 6
        if pid:
            current, pss, missed = process_sample(pid, born)
            stats = [delta(current, previous, "cpu") / TICKS, pss,
                     delta(current, previous, "read_bytes"), delta(current, previous, "write_bytes"),
                     delta(current, previous, "switch"), missed]
            previous = current
        writer.writerow([round(elapsed, 3), power, energy, *stats])
        output.flush()
    hours = (samples[-1][0] - samples[0][0]) / 3600
    watts = statistics.mean(row[1] for row in samples) / 1e6
    from_energy = (samples[0][2] - samples[-1][2]) / 1e6 / hours
    print(f"Средняя мощность ноутбука {watts:.3f} Вт, по изменению заряда {from_energy:.3f} Вт")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--pid", type=int)
    parser.add_argument("--battery", type=Path, default=Path("/sys/class/power_supply/BAT0"))
    parser.add_argument("--seconds", type=int, default=900)
    parser.add_argument("--period", type=int, default=5)
    args = parser.parse_args()
    if args.seconds <= 0 or args.period <= 0 or args.seconds % args.period or (args.pid is not None and args.pid <= 0):
        parser.error("Нужны положительные значения, время должно быть кратно интервалу.")
    os.umask(0o077)
    try:
        battery_sample(args.battery)
        with args.output.open("x", newline="") as output:
            measure(args.battery, args.pid, args.seconds, args.period, output)
    except (OSError, ValueError, RuntimeError) as error:
        parser.exit(1, f"Измерение остановлено. {error}\n")
