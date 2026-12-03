#!/usr/bin/env python3
"""Benchmark integrated CLI on identical input; profile ORT in a separate run."""
import argparse
from collections import Counter, defaultdict
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess
import tempfile
import time

import numpy as np
from PIL import Image

p = argparse.ArgumentParser()
p.add_argument('--cli', type=Path, required=True)
p.add_argument('--onnx', type=Path, required=True)
p.add_argument('--ort', type=Path, required=True)
p.add_argument('--weights', type=Path, required=True)
p.add_argument('--case', choices=['cpu', 'all', 'cpu-gpu', 'cpu-ane', 'mlx-fp32', 'mlx-fp16'], required=True)
p.add_argument('--repeats', type=int, default=3)
p.add_argument('--output-dir', type=Path, required=True)
p.add_argument('images', type=Path, nargs='+')
a = p.parse_args()
assert a.repeats >= 2
out = a.output_dir.resolve()
out.mkdir(parents=True, exist_ok=True)
report_file = out / f'{a.case}.json'
if report_file.exists():
    raise FileExistsError(report_file)
mlx = a.case.startswith('mlx-')
coreml = not mlx and a.case != 'cpu'
env = os.environ.copy()
for key in ('ALPHACUT_COREML_COMPUTE_UNITS', 'ALPHACUT_COREML_PLAN'):
    env.pop(key, None)
if coreml:
    env['ALPHACUT_COREML_COMPUTE_UNITS'] = a.case
model = a.weights / f'model.{a.case[4:]}.safetensors' if mlx else a.onnx
cmd = [str(a.cli.resolve()), '--model', str(model.resolve()), '--backend', 'mlx' if mlx else 'gpu' if coreml else 'cpu']
if not mlx:
    cmd += ['--ort', str(a.ort.resolve())]
with tempfile.TemporaryDirectory(prefix=f'{a.case}-', dir=out) as td:
    work = Path(td)
    paths = []
    for i, image in enumerate(a.images):
        for j in range(a.repeats):
            dst = work / f'{i}-{j}{image.suffix}'
            shutil.copyfile(image, dst)
            paths.append(dst)
    start = time.perf_counter()
    r = subprocess.run(['/usr/bin/time', '-l', *cmd, 'cut', '--json', *map(str, paths)], env=env, capture_output=True, text=True, check=True)
    wall = time.perf_counter() - start
    rows = [json.loads(line)['result'] for line in r.stdout.splitlines() if line.startswith('{')]
    assert len(rows) == len(paths) and all(x['device'] == ('mlx' if mlx else 'coreml' if coreml else 'cpu') and not x.get('fallback') for x in rows)
    times = [x['elapsed_ms'] for x in rows]
    def memory(key):
        m = re.search(r'(\d+)\s+' + key, r.stderr)
        return int(m[1]) if m else None
    report = {'case': a.case, 'machine': subprocess.check_output(['sysctl', '-n', 'machdep.cpu.brand_string'], text=True).strip(), 'repeats': a.repeats, 'inputs': [{'name': x.name, 'sha256': hashlib.sha256(x.read_bytes()).hexdigest(), 'dimensions': list(Image.open(x).size)} for x in a.images], 'timings_ms': times, 'warm_median_ms': statistics.median(v for i, v in enumerate(times) if i % a.repeats), 'wall_seconds': wall, 'non_cut_wall_ms': wall*1000-sum(times), 'peak_footprint_bytes': memory('peak memory footprint'), 'max_rss_bytes': memory('maximum resident set size'), 'devices': sorted(set(x['device'] for x in rows)), 'quality_vs_cpu': []}
    for i, image in enumerate(a.images):
        alpha = np.asarray(Image.open(rows[i*a.repeats]['output']).getchannel('A'), dtype=np.float32)/255
        if a.case == 'cpu':
            np.save(out / f'cpu-{i}.npy', alpha)
        else:
            ref = np.load(out / f'cpu-{i}.npy')
            diff = np.abs(ref-alpha)
            union = np.count_nonzero((ref>=.5)|(alpha>=.5))
            report['quality_vs_cpu'].append({'image': image.name, 'mae': float(diff.mean()), 'max_error': float(diff.max()), 'iou': float(np.count_nonzero((ref>=.5)&(alpha>=.5))/max(union,1))})
    print(json.dumps(report), flush=True)
    # Write timing before profiling, so a failed optional profile never loses it.
    report_file.write_text(json.dumps(report, indent=2)+'\n')
    if coreml:
        profile = work / 'profile'
        src = work / 'profile-input.png'
        shutil.copyfile(a.images[0], src)
        env['ALPHACUT_COREML_PLAN'] = '1'
        r = subprocess.run([*cmd, 'cut', '--json', '--profile', str(profile), str(src)], env=env, capture_output=True, text=True)
        (out / f'{a.case}-plan.log').write_text(r.stderr)
        traces = list(work.glob('profile*.json'))
        if r.returncode or not traces:
            report['profile_error'] = f'Exit {r.returncode}, {len(traces)} traces'
        else:
            events = json.loads(traces[0].read_text())
            nodes = [e for e in events if e.get('cat') == 'Node' and e.get('args', {}).get('provider') and e.get('name', '').endswith('_kernel_time')]
            providers = defaultdict(lambda: {'events': 0, 'duration_us': 0, 'ops': Counter()})
            for e in nodes:
                args=e['args']; v=providers[args['provider']]; v['events']+=1; v['duration_us']+=e.get('dur',0); v['ops'][args.get('op_name','unknown')]+=1
            report['ort_profile'] = dict(providers)
            report['profile_node_count'] = len(nodes)
            report['plan_log_lines'] = len(r.stderr.splitlines())
        report_file.write_text(json.dumps(report, indent=2)+'\n')
        print('PROFILE',json.dumps(report.get('ort_profile',report.get('profile_error'))),flush=True)
