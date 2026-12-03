#!/usr/bin/env python3
"""Measure a BEN3 ONNX variant in the same CLI, with independent provider trace."""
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

p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--cli', type=Path, required=True)
p.add_argument('--model', type=Path, required=True)
p.add_argument('--ort', type=Path, required=True)
p.add_argument('--case', required=True)
p.add_argument('--backend', choices=['cpu','gpu'],default='gpu')
p.add_argument('--repeats',type=int,default=3)
p.add_argument('--output-dir',type=Path,required=True)
p.add_argument('--reference',default='cpu')
p.add_argument('images',type=Path,nargs='+')
a=p.parse_args(); assert a.repeats >= 2
out=a.output_dir.resolve(); out.mkdir(parents=True,exist_ok=True)
report_path=out/f'{a.case}.json'
if report_path.exists(): raise FileExistsError(report_path)
cmd=[str(a.cli.resolve()),'--ort',str(a.ort.resolve()),'--model',str(a.model.resolve()),'--backend',a.backend,'cut','--json']
with tempfile.TemporaryDirectory(prefix=f'{a.case}-',dir=out) as td:
    d=Path(td); paths=[]
    for i,img in enumerate(a.images):
        for j in range(a.repeats):
            dst=d/f'{i}-{j}{img.suffix}'; shutil.copyfile(img,dst); paths.append(dst)
    t=time.perf_counter(); r=subprocess.run(['/usr/bin/time','-l',*cmd,*map(str,paths)],capture_output=True,text=True); wall=time.perf_counter()-t
    if r.returncode: raise RuntimeError(r.stderr+'\n'+r.stdout)
    rows=[json.loads(l)['result'] for l in r.stdout.splitlines() if l.startswith('{')]; assert len(rows)==len(paths)
    assert all(x['device']==('cpu' if a.backend=='cpu' else 'coreml') and not x.get('fallback') for x in rows)
    times=[x['elapsed_ms'] for x in rows]
    def metric(k):
        m=re.search(r'(\d+)\s+'+k,r.stderr); return int(m[1]) if m else None
    report={'case':a.case,'backend':a.backend,'model_sha256':hashlib.file_digest(a.model.open('rb'),'sha256').hexdigest(),'inputs':[{'name':img.name,'sha256':hashlib.file_digest(img.open('rb'),'sha256').hexdigest()} for img in a.images],'timings_ms':times,'warm_median_ms':statistics.median(v for i,v in enumerate(times) if i%a.repeats),'wall_seconds':wall,'non_cut_wall_ms':wall*1000-sum(times),'peak_footprint_bytes':metric('peak memory footprint'),'max_rss_bytes':metric('maximum resident set size'),'quality':[]}
    for i,img in enumerate(a.images):
        alpha=np.asarray(Image.open(rows[i*a.repeats]['output']).getchannel('A'),dtype=np.int16)
        if a.case==a.reference: np.save(out/f'{a.reference}-{i}.npy',alpha)
        else:
            ref=np.load(out/f'{a.reference}-{i}.npy'); diff=np.abs(ref-alpha); union=np.count_nonzero((ref>=128)|(alpha>=128)); report['quality'].append({'image':img.name,'mae_8bit':float(diff.mean()),'max_error_8bit':int(diff.max()),'iou':float(np.count_nonzero((ref>=128)&(alpha>=128))/max(union,1))})
    report_path.write_text(json.dumps(report,indent=2)+'\n'); print(json.dumps(report),flush=True)
    if a.backend=='gpu':
        src=d/'profile.png'; shutil.copyfile(a.images[0],src)
        r=subprocess.run([*cmd,'--profile',str(d/'trace'),str(src)],capture_output=True,text=True)
        traces=list(d.glob('trace*.json'))
        if r.returncode or not traces: report['profile_error']=r.stderr[-2000:]
        else:
            providers=defaultdict(lambda:{'events':0,'duration_us':0,'ops':Counter()})
            for e in json.loads(traces[0].read_text()):
                args=e.get('args',{}); provider=args.get('provider')
                if e.get('cat')!='Node' or not provider or not e.get('name','').endswith('_kernel_time'): continue
                v=providers[provider]; v['events']+=1; v['duration_us']+=e.get('dur',0); v['ops'][args.get('op_name','unknown')]+=1
            report['profile']=dict(providers)
        report_path.write_text(json.dumps(report,indent=2)+'\n'); print('PROFILE',json.dumps(report.get('profile',report.get('profile_error'))),flush=True)
