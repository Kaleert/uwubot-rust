#!/usr/bin/env python3
"""Compare the declared request surface of the pinned Java and Rust endpoints."""

import argparse
import hashlib
import json
import re
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
JAVA_SOURCE = Path("src/main/java/pro/kaleert/nyagram")
JAVA_TOKEN = re.compile(r"""//[^\n]*|/\*.*?\*/|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|[{}]""", re.S)


def class_members(source):
    """Keep declarations in the outer class, dropping comments and nested bodies."""
    opening = re.search(r"\bpublic\s+class\s+\w+[^{}]*\{", source)
    if opening is None:
        raise ValueError("Could not locate the Java request class")
    header = opening.group()
    source = source[opening.end():]
    members = []
    depth = 0
    previous = 0
    for match in JAVA_TOKEN.finditer(source):
        if depth == 0:
            members.append(source[previous:match.start()])
        token = match.group()
        if token == "{":
            if depth == 0:
                members.append(" { ")
            depth += 1
        elif token == "}":
            if depth == 0:
                return header, "".join(members)
            depth -= 1
            if depth == 0:
                members.append(" } ")
        elif depth == 0:
            members.append(" " if token.startswith("/") else token)
        previous = match.end()
    raise ValueError("Unclosed Java request class")


def inspect_endpoint(java_root, mapping, schema):
    endpoint = mapping["endpoint"]
    java = (java_root / mapping["java"]).read_bytes()
    if hashlib.sha256(java).hexdigest() != mapping["sha256"]:
        raise ValueError(f"{endpoint}: Java file differs from the pinned inventory")
    java = java.decode()
    header, members = class_members(java)
    java_fields = set(re.findall(r'@JsonProperty\(\s*"([^"]+)"\s*\)', members))
    return_match = re.search(r"public\s+([\w.<>, ?]+)\s+deserializeResponse\s*\(", members)
    if return_match:
        java_response = re.sub(r"\b(?:\w+\.)+(\w+)", r"\1", return_match[1].strip())
        java_response = re.sub(r"^List<(.+)>$", r"Array of \1", java_response)
    elif "extends BotApiMethodBoolean" in header:
        java_response = "Boolean"
    else:
        raise ValueError(f"{endpoint}: Java response type not found")

    rust = (ROOT / mapping["rust"]).read_text()
    rust_names = set(re.findall(r'#\[serde\(\s*rename\s*=\s*"([^"]+)"', rust))
    rust_response = re.search(r"type Response = ([^;]+);", rust)
    method_name = re.search(r"""const NAME: &'static str = "([^"]+)";""", rust)
    fields = {field["name"] for field in schema["fields"]}
    if rust_names != fields or not rust_response or not method_name or method_name[1] != endpoint:
        raise ValueError(f"{endpoint}: generated Rust declaration differs from the schema")
    if schema_result(rust_response[1]) != schema["returns"]:
        raise ValueError(f"{endpoint}: generated Rust response differs from the schema")
    rust_validation = re.search(r"fn validate\(&self\)[^{]+\{(.*?)\n    \}", rust, flags=re.S)
    if not rust_validation:
        raise ValueError(f"{endpoint}: generated Rust validation method not found")
    java_validation = re.search(
        r"void validate\([^)]*\)\s*(?:throws [\w., ]+)?\{(.*?)\}", java, flags=re.S
    )
    return {
        "endpoint": endpoint,
        "java_file": mapping["java"],
        "rust_file": mapping["rust"],
        "java_only_fields": sorted(java_fields - fields),
        "rust_only_fields": sorted(fields - java_fields),
        "java_response": java_response,
        "rust_response": rust_response[1],
        "schema_response": schema["returns"],
        "java_has_validation": bool(
            java_validation and re.sub(r"//[^\n]*|/\*.*?\*/", "", java_validation[1], flags=re.S).strip()
        ),
        "rust_has_validation": rust_validation[1].strip() != "Ok(())",
    }


def schema_result(rust_type):
    if rust_type.startswith("Vec<") and rust_type.endswith(">"):
        return "Array of " + schema_result(rust_type[4:-1])
    return {"bool": "Boolean", "i64": "Integer", "f64": "Float",
            "MessageOrBoolean": "Message or Boolean"}.get(rust_type, rust_type)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--java-root", required=True, type=Path)
    parser.add_argument("--json", action="store_true", help="Print a per-endpoint report")
    args = parser.parse_args()
    inventory = json.loads((ROOT / "schema/java-parity.json").read_text())
    schema = json.loads((ROOT / "schema/bot-api-10.4.json").read_text())["methods"]
    methods = [
        inspect_endpoint(args.java_root / JAVA_SOURCE, mapping, schema[mapping["endpoint"]])
        for mapping in inventory["files"]
        if mapping["coverage"] == "typed-endpoint"
    ]
    methods.sort(key=lambda item: item["endpoint"])
    if args.json:
        print(json.dumps(methods, ensure_ascii=False, indent=2))
        return
    fields = sum(bool(item["java_only_fields"] or item["rust_only_fields"]) for item in methods)
    validators = sum(item["java_has_validation"] and not item["rust_has_validation"] for item in methods)
    print(f"{len(methods)} shared requests checked, {fields} with declared field differences")
    print(f"{validators} Java validators have a body where the Rust validator is empty")
    for item in methods:
        if item["java_response"] != item["schema_response"]:
            print(f'{item["endpoint"]}: Java {item["java_response"]}, Rust {item["rust_response"]}')


if __name__ == "__main__":
    main()
