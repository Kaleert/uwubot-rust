#!/usr/bin/env python3
"""Regenerate/check deterministic fixtures using the actual Java Nyagram JAR."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
from java_dependencies import classpath

parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument('--java-jar',type=Path,required=True)
parser.add_argument('--cache',type=Path,default=Path('/tmp/nyagram-memory-bench'))
parser.add_argument('--write',action='store_true')
args=parser.parse_args()
root=Path(__file__).resolve().parents[1]
fixture=root/'tests/fixtures/java-runtime-behavior.json'
snapshot=json.loads(fixture.read_text())
cp=classpath(args.java_jar,args.cache)
with tempfile.TemporaryDirectory(prefix='nyagram-java-runtime-') as directory:
    subprocess.run(['javac','-cp',cp,'-d',directory,str(root/'benchmarks/RuntimeBehavior.java')],check=True)
    source=Path(directory)/'cases.json';source.write_text(json.dumps(snapshot['cases'],ensure_ascii=False))
    run=subprocess.run(['java','-cp',cp+os.pathsep+directory,'RuntimeBehavior',str(source)],check=True,capture_output=True,text=True)
    current={'java_jar_sha256':hashlib.sha256(args.java_jar.read_bytes()).hexdigest(),
             'harness_sha256':hashlib.sha256((root/'benchmarks/RuntimeBehavior.java').read_bytes()).hexdigest(),
             'cases':json.loads(run.stdout)}
    if args.write:fixture.write_text(json.dumps(current,ensure_ascii=False,indent=2)+'\n')
    elif snapshot!=current:raise SystemExit('Java runtime behavior changed; inspect fixtures before accepting')
print(f'{len(current["cases"])} actual Java runtime behavior fixtures verified')
