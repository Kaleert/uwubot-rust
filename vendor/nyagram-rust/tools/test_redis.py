#!/usr/bin/env python3
"""Run Redis integration tests against a temporary server, with no TCP listener."""
import argparse,os,subprocess,tempfile,time
from pathlib import Path
parser=argparse.ArgumentParser();parser.add_argument('--server',default='redis-server');args=parser.parse_args()
with tempfile.TemporaryDirectory(prefix='nyagram-redis-') as directory:
 socket=Path(directory)/'redis.sock'
 process=subprocess.Popen([args.server,'--port','0','--unixsocket',str(socket),'--save','','--appendonly','no','--dir',directory],stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
 try:
  for _ in range(100):
   if socket.exists():break
   if process.poll() is not None:raise RuntimeError(process.stderr.read().decode())
   time.sleep(.05)
  else:raise RuntimeError('Redis socket did not appear')
  environment=dict(os.environ,NYAGRAM_TEST_REDIS_URL='redis+unix://'+str(socket))
  result=subprocess.run(['cargo','test','--locked','--features','redis','--test','redis_session_store','--','--ignored'],env=environment)
 finally:
  process.terminate()
  try:process.wait(timeout=5)
  except subprocess.TimeoutExpired:process.kill();process.wait()
 raise SystemExit(result.returncode)
