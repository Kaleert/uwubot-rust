#!/usr/bin/env python3
"""Compare actual Java/Rust dispatch on identical JSON, with no Telegram traffic.
Downloads pinned Java dependencies from Maven Central into a temporary cache.
Reports process maximum RSS, not retained heap or complete production bot memory.
"""
import argparse,json,os,re,subprocess
from pathlib import Path
parser=argparse.ArgumentParser();parser.add_argument('--java-jar',type=Path,required=True);parser.add_argument('--iterations',type=int,default=100000);parser.add_argument('--runs',type=int,default=3);parser.add_argument('--cache',type=Path,default=Path('/tmp/nyagram-memory-bench'));parser.add_argument('--output',type=Path,default=Path('benchmarks/results.json'));args=parser.parse_args()
if args.iterations<1 or args.runs<1:parser.error('iterations/runs must be positive')
args.cache.mkdir(parents=True,exist_ok=True)
measure=args.cache/'measure'
subprocess.run(['cc','-O2','benchmarks/measure.c','-o',str(measure)],check=True)
from java_dependencies import classpath as java_classpath
classpath=java_classpath(args.java_jar,args.cache);subprocess.run(['javac','-cp',classpath,'-d',str(args.cache),'benchmarks/Dispatch.java'],check=True)
def build(features):
 print('Building Rust benchmark: '+', '.join(features),flush=True)
 run=subprocess.run(['cargo','build','--release','--bench','dispatch','--message-format=json','--locked',*features],text=True,capture_output=True)
 if run.returncode:raise RuntimeError('Rust benchmark build failed:\n'+run.stderr[-6000:])
 artifacts=[json.loads(line) for line in run.stdout.splitlines() if line.startswith('{')]
 executables=[item['executable'] for item in artifacts if item.get('reason')=='compiler-artifact' and item.get('target',{}).get('name')=='dispatch' and item.get('executable')]
 if len(executables)!=1:raise RuntimeError('benchmark executable not found')
 return executables[0]
binaries={'rust-minimal':build(['--no-default-features']),'rust-all-features':build(['--all-features'])}
commands={name:[binary,str(args.iterations)] for name,binary in binaries.items()}
commands.update({'java-default':['java','-cp',classpath+os.pathsep+str(args.cache),'Dispatch',str(args.iterations)],'java-small-heap':['java','-Xms16m','-Xmx64m','-XX:+UseSerialGC','-cp',classpath+os.pathsep+str(args.cache),'Dispatch',str(args.iterations)]})
source_hash=__import__('hashlib').sha256()
for path in sorted([*Path('src').rglob('*.rs'),Path('Cargo.toml'),Path('Cargo.lock'),Path('benchmarks/dispatch.rs')]):source_hash.update(str(path).encode()+b'\0'+path.read_bytes())
results={'rust_sources_sha256':source_hash.hexdigest(),'measured_on':__import__('datetime').date.today().isoformat(),'harness_sha256':{str(path):__import__('hashlib').sha256(path.read_bytes()).hexdigest() for path in [Path('benchmarks/Dispatch.java'),Path('benchmarks/dispatch.rs'),Path('benchmarks/measure.c')]},'iterations':args.iterations,'java_jar_sha256':__import__('hashlib').sha256(args.java_jar.read_bytes()).hexdigest(),'scope':'JSON parse + actual registry/dispatcher + empty handler; two runtime workers, sequential awaiting, each update scheduled on a worker; no HTTP calls, no Spring Boot container; maximum process RSS includes startup and warmup','runs':{},'versions':{tool:subprocess.run(command,text=True,capture_output=True,check=True).stdout+subprocess.run(command,text=True,capture_output=True,check=True).stderr for tool,command in [('rust',['rustc','--version']),('java',['java','-version'])]}}
for name,command in commands.items():
 results['runs'][name]=[]
 for i in range(args.runs):
  run=subprocess.run([str(measure),*command],text=True,capture_output=True,check=True,env=dict(os.environ,LC_ALL='C'))
  rss=int(re.search(r'peak_rss_kib=(\d+)',run.stderr).group(1));seconds=float(re.search(r'seconds=([\d.]+)',run.stdout).group(1));results['runs'][name].append({'peak_rss_kib':rss,'seconds':seconds});print(f'{name} run={i+1} peak_rss_kib={rss} seconds={seconds}',flush=True)
args.output.write_text(json.dumps(results,indent=2)+'\n')
