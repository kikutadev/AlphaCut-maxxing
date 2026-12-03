#!/usr/bin/env python3
"""Compare the released ONNX CLI to the existing Python MLX reference (not Rust MLX)."""
import argparse, json, pathlib, shutil, statistics, subprocess, tempfile, time
import numpy as np
from PIL import Image
import mlx.core as mx
from ben3_mlx import BEN3

p=argparse.ArgumentParser(); p.add_argument('--cli',type=pathlib.Path,required=True); p.add_argument('--onnx',type=pathlib.Path,required=True); p.add_argument('--weights',type=pathlib.Path,required=True); p.add_argument('--output',type=pathlib.Path,required=True); p.add_argument('images',type=pathlib.Path,nargs='+'); a=p.parse_args()
if a.output.exists(): raise FileExistsError(a.output)
report={'scope':'released CLI end-to-end vs Python MLX end-to-end reference; no Rust MLX timing; 1 first + 3 warm repetitions per image; no flip ensemble, strength 0', 'images':[x.name for x in a.images], 'onnx':{}, 'mlx':{}}
with tempfile.TemporaryDirectory(prefix='bench-',dir=a.output.parent) as td:
    d=pathlib.Path(td); masks={}
    for backend in ['gpu','cpu']:
        folder=d/backend; folder.mkdir(); inputs=[]
        for image in a.images:
            for i in range(4):
                dst=folder/f'{image.stem}-{i}{image.suffix}'; shutil.copyfile(image,dst); inputs.append(dst)
        cmd=['/usr/bin/time','-l',str(a.cli.resolve()),'--model',str(a.onnx.resolve()),'--backend',backend,'cut','--json',*map(str,inputs)]
        start=time.perf_counter(); r=subprocess.run(cmd,capture_output=True,text=True); wall=time.perf_counter()-start
        if r.returncode: raise RuntimeError(r.stderr+'\n'+r.stdout)
        rows=[json.loads(line)['result'] for line in r.stdout.splitlines() if line.startswith('{')]; assert len(rows)==len(inputs)
        report['onnx'][backend]={'wall_seconds':wall,'timings_ms':[x['elapsed_ms'] for x in rows],'devices':sorted(set(x['device'] for x in rows)),'fallbacks':[x.get('fallback') for x in rows if x.get('fallback')],'time_l':r.stderr[-3000:]}
        masks[backend]=[np.asarray(Image.open(rows[i*4]['output']).getchannel('A'),dtype=np.float32)/255 for i in range(len(a.images))]
        print(backend,report['onnx'][backend],flush=True)
    for prec in ['fp32','fp16']:
        mx.clear_cache(); mx.reset_peak_memory(); start=time.perf_counter(); model=BEN3(a.weights/f'model.{prec}.safetensors',precision=prec); load=time.perf_counter()-start; timings=[]; metrics=[]
        for i,image in enumerate(a.images):
            for rep in range(4):
                start=time.perf_counter(); im=Image.open(image); out=model.inference(im); out.save(d/'mlx.png'); elapsed=(time.perf_counter()-start)*1000; timings.append(elapsed)
                if rep==0:
                    alpha=np.asarray(out.getchannel('A'),dtype=np.float32)/255
                    for backend in masks:
                        ref=masks[backend][i]; diff=np.abs(ref-alpha); union=np.count_nonzero((ref>=.5)|(alpha>=.5)); metrics.append({'image':image.name,'reference':backend,'alpha_mae':float(diff.mean()),'alpha_max':float(diff.max()),'iou':float(np.count_nonzero((ref>=.5)&(alpha>=.5))/max(union,1))})
        report['mlx'][prec]={'load_seconds':load,'timings_ms':timings,'allocator_peak_bytes':mx.get_peak_memory(),'metrics':metrics}; print(prec,report['mlx'][prec],flush=True); del model; mx.clear_cache()
a.output.write_text(json.dumps(report,indent=2)+'\n')
