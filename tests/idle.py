#!/usr/bin/python3
"""Sample a quiet Linux desktop. Run unchanged on each machine being compared."""
import argparse
import json
import os
from pathlib import Path
import statistics
import time

PROC = Path('/proc')


def cpu():
    with (PROC / 'stat').open() as stream:
        # Guest and guest_nice duplicate time already counted in user and nice.
        user, nice, system, idle, wait, irq, softirq, steal = map(int, next(stream).split()[1:9])
    busy = user + nice + system + irq + softirq
    return busy, busy + idle + wait + steal


def crash_reservation():
    # The kernel withholds this memory before reporting MemTotal.
    try:
        return int(Path('/sys/kernel/kexec_crash_size').read_text()) / (1024 * 1024)
    except OSError:
        return None


def memory():
    fields = {}
    for line in (PROC / 'meminfo').read_text().splitlines():
        key, value, *_ = line.split()
        fields[key] = int(value)
    total = fields['MemTotal:'] / 1024
    used = total - fields['MemAvailable:'] / 1024
    swapped = (fields['SwapTotal:'] - fields['SwapFree:']) / 1024
    return total, used, swapped


def processes():
    for path in PROC.glob('[0-9]*'):
        try:
            # comm can contain spaces and closing parentheses. Match PID and
            # start time to avoid charging a new process for a recycled PID.
            name, fields = (path / 'stat').read_bytes().rsplit(b')', 1)
            fields = fields.split()
            yield (path, fields[19]), name.split(b'(', 1)[1].decode(errors='replace'), (
                int(fields[11]) + int(fields[12]))
        except OSError:
            continue


def leaders(before, seconds, count):
    ticks = os.sysconf('SC_CLK_TCK') * seconds
    resident, active = [], []
    for key, name, used in processes():
        path, _ = key
        if key in before and used > before[key]:
            active.append((round(100 * (used - before[key]) / ticks, 3), name))
        try:
            with (path / 'smaps_rollup').open() as stream:
                for line in stream:
                    if line.startswith('Pss:'):
                        resident.append((round(int(line.split()[1]) / 1024, 2), name))
                        break
        except OSError:
            continue
    return {'top_pss_mib': sorted(resident, reverse=True)[:count],
            'top_cpu_pct_one_core': sorted(active, reverse=True)[:count]}


def sample(seconds, count):
    before = {key: ticks for key, _, ticks in processes()} if count else {}
    start = time.monotonic()
    busy, total = cpu()
    ram, swap = [], []
    for i in range(seconds):
        time.sleep(max(0, start + i + 1 - time.monotonic()))
        mem_total, used, swapped = memory()
        ram.append(used)
        swap.append(swapped)
    end_busy, end_total = cpu()
    elapsed = time.monotonic() - start
    result = {
        'seconds': round(elapsed, 2), 'cpus': os.cpu_count(), 'kernel': os.uname().release,
        'mem_total_mib': round(mem_total, 2), 'crash_reserved_mib': crash_reservation(),
        'ram_mib': round(statistics.median(ram), 2),
        'swap_mib': round(statistics.median(swap), 2),
        'cpu_pct': round(100 * (end_busy - busy) / (end_total - total), 3),
    }
    if count:
        result.update(leaders(before, elapsed, count))
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--settle', type=int, default=120, help='initial wait in seconds')
    parser.add_argument('--seconds', type=int, default=60, help='duration per window')
    parser.add_argument('--repeat', type=int, default=3, help='number of windows')
    parser.add_argument('--top', type=int, default=0, help='include N process names by PSS and CPU')
    args = parser.parse_args()
    if min(args.seconds, args.repeat) < 1 or min(args.settle, args.top) < 0:
        parser.error('use positive durations and repeats, nonnegative settle and top')
    time.sleep(args.settle)
    for _ in range(args.repeat):
        print(json.dumps(sample(args.seconds, args.top)), flush=True)
