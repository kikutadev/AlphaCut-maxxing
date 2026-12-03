#!/usr/bin/env python3
"""Benchmark ONNX and Rust MLX with shared AlphaCut Rust pre/postprocessing."""
import argparse, hashlib, json, pathlib, re, shutil, statistics, subprocess, tempfile, time
import numpy as np
from PIL import Image

p=argparse.ArgumentParser(); p.add_argument('--cli',type=pathlib.Path,required=True); p.add_argument('--mlx',type=pathlib.Path,required=True); p.add_argument('--onnx',type=pathlib.Path,required=True); p.add_argument('--weights',type=pathlib.Path,required=True); p.add_argument('--output',type=pathlib.Path,required=True); p.add_argument('--repeats',type=int,default=4); p.add_argument('images',type=pathlib.Path,nargs='+'); a=p.parse_args()
if a.repeats < 2: raise ValueError('At least two repeats required')
if a.output.exists(): raise FileExistsError(a.output)
report={'scope':'same Rust pre/postprocessing, 1024px, 1 initial + warm repetitions per image, strength=0, flip disabled; warm median excludes first per image','repeats_per_image':a.repeats,'machine':subprocess.check_output(['sysctl','-n','machdep.cpu.brand_string'],text=True).strip(),'inputs':[{'name':x.name,'sha256':hashlib.sha256(x.read_bytes()).hexdigest(),'dimensions':list(Image.open(x).size)} for x in a.images],'engines':{},'quality':[]}
with tempfile.TemporaryDirectory(prefix='native-bench-',dir=a.output.parent) as td:
    d=pathlib.Path(td); masks={}
    for name in ['coreml','cpu','mlx-fp32','mlx-fp16']:
        folder=d/name; folder.mkdir(); paths=[]; outputs=[]
        for i,image in enumerate(a.images):
            for j in range(a.repeats):
                dst=folder/f'{i}-{j}{image.suffix}'; shutil.copyfile(image,dst); paths.append(dst); outputs.append(folder/f'{i}-{j}-mlx.png')
        native=name.startswith('mlx-')
        if native:
            cmd=[str(a.mlx.resolve()),str((a.weights/f'model.{name[4:]}.safetensors').resolve()),*[str(x) for pair in zip(paths,outputs) for x in pair]]
        else:
            cmd=[str(a.cli.resolve()),'--model',str(a.onnx.resolve()),'--backend','gpu' if name=='coreml' else 'cpu','cut','--json',*map(str,paths)]
        start=time.perf_counter(); r=subprocess.run(['/usr/bin/time','-l',*cmd],capture_output=True,text=True); wall=time.perf_counter()-start
        if r.returncode: raise RuntimeError(r.stderr+'\n'+r.stdout)
        if native:
            timings=[int(x) for x in re.findall(r'^(\d+) ms$',r.stdout,re.M)]; devices=['mlx']; fallback=[]
        else:
            rows=[json.loads(line)['result'] for line in r.stdout.splitlines() if line.startswith('{')]; timings=[x['elapsed_ms'] for x in rows]; outputs=[pathlib.Path(x['output']) for x in rows]; devices=sorted(set(x['device'] for x in rows)); fallback=[x.get('fallback') for x in rows if x.get('fallback')]
        assert len(timings)==len(paths); warm=[v for i,v in enumerate(timings) if i%a.repeats];
        def metric(key):
            m=re.search(r'(\d+)\s+'+key,r.stderr); return int(m[1]) if m else None
        report['engines'][name]={'wall_seconds':wall,'timings_ms':timings,'warm_median_ms':statistics.median(warm),'devices':devices,'fallbacks':fallback,'max_rss_bytes':metric('maximum resident set size'),'peak_footprint_bytes':metric('peak memory footprint'),'load_ms':(int(re.search(r'load_ms=(\d+)',r.stderr)[1]) if native else None)}
        masks[name]=[np.asarray(Image.open(outputs[i*a.repeats]).getchannel('A'),dtype=np.float32)/255 for i in range(len(a.images))]
        print(name,report['engines'][name],flush=True)
    for name in ['coreml','mlx-fp32','mlx-fp16']:
        for i,image in enumerate(a.images):
            ref=masks['cpu'][i]; alpha=masks[name][i]; diff=np.abs(ref-alpha); union=np.count_nonzero((ref>=.5)|(alpha>=.5)); report['quality'].append({'image':image.name,'engine':name,'reference':'cpu','alpha_mae':float(diff.mean()),'alpha_max':float(diff.max()),'mask_iou':float(np.count_nonzero((ref>=.5)&(alpha>=.5))/max(union,1))})
    print(report['quality'],flush=True)
a.output.write_text(json.dumps(report,indent=2)+'\n')
