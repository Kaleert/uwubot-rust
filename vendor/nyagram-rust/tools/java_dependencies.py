"""Pinned dependencies shared by local Java reference harnesses."""
from pathlib import Path
import os
import urllib.request

ARTIFACTS = [('org.springframework', name, '6.1.1') for name in
             ['spring-core', 'spring-jcl', 'spring-beans', 'spring-context', 'spring-expression', 'spring-aop']]
ARTIFACTS += [('org.slf4j', 'slf4j-api', '2.0.9'), ('org.slf4j', 'slf4j-nop', '2.0.9')]
ARTIFACTS += [('com.fasterxml.jackson.core', name, '2.15.3') for name in
              ['jackson-annotations', 'jackson-core', 'jackson-databind']]
ARTIFACTS += [('jakarta.annotation', 'jakarta.annotation-api', '2.1.1')]


def classpath(java_jar: Path, cache: Path) -> str:
    cache.mkdir(parents=True, exist_ok=True)
    jars = [java_jar.resolve()]
    for group, name, version in ARTIFACTS:
        path = cache / f'{name}-{version}.jar'
        if not path.exists():
            url = f'https://repo.maven.apache.org/maven2/{group.replace(".", "/")}/{name}/{version}/{name}-{version}.jar'
            with urllib.request.urlopen(url, timeout=30) as response:
                path.write_bytes(response.read())
        jars.append(path)
    return os.pathsep.join(map(str, jars))
