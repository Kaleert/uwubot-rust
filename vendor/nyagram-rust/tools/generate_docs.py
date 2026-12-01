#!/usr/bin/env python3
"""Build stable rustdoc and export Nyagram API documentation as YAML."""

import argparse
import json
import os
import re
import subprocess
import tempfile
from collections import defaultdict
from html.parser import HTMLParser
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ITEM = re.compile(r"^(struct|enum|trait|fn|type|constant|static|union|macro|attr|derive)\.(.+)\.html$")
VOID_TAGS = frozenset("area base br col embed hr img input link meta param source track wbr".split())


class Element:
    def __init__(self, tag="", attrs=(), parent=None):
        self.tag, self.attrs, self.parent = tag, dict(attrs), parent
        self.children = []

    @property
    def id(self):
        return self.attrs.get("id", "")

    def has_class(self, name):
        return name in self.attrs.get("class", "").split()

    def descendants(self):
        for child in self.children:
            if isinstance(child, Element):
                yield child
                yield from child.descendants()

    def text(self):
        if self.has_class("anchor") or self.has_class("hideme"):
            return ""
        content = "".join(child.text() if isinstance(child, Element) else child for child in self.children)
        return " " + content if self.has_class("where") else content


class Rustdoc(HTMLParser):
    def __init__(self, path):
        super().__init__()
        self.root = self.current = Element()
        raw = path.read_text(encoding="utf-8")
        start = raw.find("<main")
        end = raw.find("</main>", start)
        if start == -1 or end == -1:
            raise ValueError(f"missing rustdoc content in {path}")
        self.feed(raw[start:end])
        self.close()

    def handle_starttag(self, tag, attrs):
        node = Element(tag, attrs, self.current)
        self.current.children.append(node)
        if tag not in VOID_TAGS:
            self.current = node

    def handle_endtag(self, tag):
        node = self.current
        while node.parent:
            if node.tag == tag:
                self.current = node.parent
                break
            node = node.parent

    def handle_data(self, data):
        self.current.children.append(data)


def inline_text(node):
    return "".join(
        child if isinstance(child, str)
        else f"`{child.text()}`" if child.tag == "code"
        else inline_text(child) if not (child.has_class("anchor") or child.has_class("doc-anchor")) else ""
        for child in node.children
    )


def doc_text(node):
    if node is None:
        return ""
    blocks = []
    for child in node.children:
        if isinstance(child, Element):
            text = inline_text(child).strip()
            if child.tag.startswith("h") and child.tag[1:].isdigit():
                text = f"### {text}"
            elif child.tag == "pre" or child.has_class("example-wrap"):
                text = "```rust\n" + child.text().strip() + "\n```"
            elif child.tag in ("ul", "ol"):
                text = "\n".join(
                    "- " + inline_text(item).strip()
                    for item in child.children if isinstance(item, Element) and item.tag == "li"
                )
            if text:
                blocks.append(text)
        elif child.strip():
            blocks.append(child.strip())
    return "\n\n".join(blocks)


SECTION_NAMES = {
    "параметры": "parameters", "arguments": "parameters", "parameters": "parameters",
    "возвращаемое значение": "returns", "returns": "returns",
    "доступность": "since", "since": "since",
    "errors": "errors", "ошибки": "errors",
    "panics": "panics", "паники": "panics",
    "safety": "safety", "безопасность": "safety",
    "examples": "example", "пример": "example", "примеры": "example",
}


def split_docs(text):
    parts = defaultdict(list)
    section = "description"
    in_code = False
    for line in text.splitlines():
        if line.startswith("```"):
            in_code = not in_code
        if not in_code and line.startswith("### "):
            name = SECTION_NAMES.get(line[4:].strip().casefold())
            if name:
                section = name
                continue
            section = "description"
        parts[section].append(line)
    return {key: "\n".join(lines).strip() for key, lines in parts.items()}


def extra_docs(sections):
    extra = {key: sections[key] for key in ("example", "panics", "safety") if sections.get(key)}
    version = re.search(r"\b\d+\.\d+\.\d+(?:-[\w.]+)?\b", sections.get("since", ""))
    if version:
        extra["since"] = version[0]
    return extra


def following_blocks(node):
    """Return the status badges and documentation that follow a declaration."""
    for child in node.parent.children[node.parent.children.index(node) + 1:]:
        if not isinstance(child, Element):
            continue
        if child.has_class("item-info"):
            yield child
            continue
        if child.has_class("docblock"):
            yield child
        break


def following_docs(node):
    if node.parent.tag == "summary":
        node = node.parent
    return next((doc_text(block) for block in following_blocks(node)
                 if block.has_class("docblock")), "")


def deprecation(node):
    if node is None:
        return {}
    for block in following_blocks(node):
        for badge in block.descendants():
            if badge.has_class("deprecated"):
                message = "".join(child.text() if isinstance(child, Element) else child
                                  for child in badge.children
                                  if not isinstance(child, Element) or not child.has_class("emoji"))
                label, _, description = message.partition(":")
                return {"deprecation": {"isDeprecated": True,
                                        "since": label.strip().removeprefix("Deprecated").strip().removeprefix("since "),
                                        "description": description.strip()}}
    return {}


def source_link(elements):
    for element in elements:
        if not element.has_class("src"):
            continue
        match = re.search(r"(?:^|/)src/(nyagram(?:_macros)?)/(.+\.rs)\.html#(\d+)",
                          element.attrs.get("href", ""))
        if match:
            crate, path, line = match.groups()
            directory = "macros/src" if crate == "nyagram_macros" else "src"
            return {"source": f"{directory}/{path}", "line": int(line)}
    return {"line": 0}


def parse_signature(signature):
    fn = re.search(r"\bfn\s+(?:r#)?\w+", signature)
    if fn is None:
        return [], "()"
    # Rustdoc renders nested generic, tuple, array, and function-pointer types.
    # Track nesting so commas inside those types do not split parameters.
    stack, start, begin, parameters = [], None, None, []
    for pos in range(fn.end(), len(signature)):
        char = signature[pos]
        if char in "<([{":
            if char == "(" and not stack and begin is None:
                begin = start = pos + 1
            stack.append(char)
        elif char in ">)]}" and stack and not (char == ">" and signature[pos - 1] == "-"):
            if stack[-1] != {">": "<", ")": "(", "]": "[", "}": "{"}[char]:
                continue
            stack.pop()
            if not stack and begin is not None:
                parameters.append(signature[start:pos].strip())
                tail = re.split(r"\s+where\b", signature[pos + 1:].strip(), maxsplit=1)[0].rstrip(";")
                output = tail.removeprefix("->").strip() if tail.startswith("->") else "()"
                break
        elif char == "," and begin is not None and stack == ["("]:
            parameters.append(signature[start:pos].strip())
            start = pos + 1
    else:
        output = "()"
    result = []
    for value in filter(None, parameters):
        name, sep, kind = value.partition(": ")
        result.append({"name": name if sep else "self", "type": kind if sep else value, "desc": ""})
    return result, output


def method_doc(name, signature, description, anchor="", location=None):
    params, returns = parse_signature(signature)
    sections = split_docs(description)
    argument_docs = dict(re.findall(r"^- `([^\n`]+)`\s*(?:—|:|-)\s*(.+)$",
                                    sections.get("parameters", ""), re.M))
    for parameter in params:
        parameter["desc"] = argument_docs.get(parameter["name"], "")
    return {"name": name, "anchor": anchor or name, "tag": "API", "signature": signature,
            "description": sections.get("description", ""), "parameters": params,
            "returns": {"type": returns, "desc": sections.get("returns", "")},
            "exceptions": [{"type": "Error", "desc": sections["errors"]}] if sections.get("errors") else [],
            **extra_docs(sections),
            **(location or {"line": 0})}


def item_doc(path, kind, name, internal=False):
    elements = list(Rustdoc(path).root.descendants())
    header = next((e for e in elements if e.has_class("main-heading")), None)
    location = source_link(header.descendants()) if header else {}
    if "source" not in location:
        return None
    declaration = next((e for e in elements if e.has_class("item-decl")), None)
    top_docs = next((e for e in elements if e.has_class("top-doc")), None)
    description = doc_text(next((e for e in top_docs.descendants()
                                 if e.has_class("docblock")), None)) if top_docs else ""
    signature = declaration.text().strip() if declaration else ""
    fields, variants, constructors, methods = [], [], [], []

    if kind == "fn":
        methods.append({**method_doc(name, signature, description, location=location),
                        **deprecation(declaration)})
    for element in elements:
        anchor = element.id
        if anchor.startswith("structfield.") or re.fullmatch(r"variant\.[^.]+\.field\.[^.]+", anchor):
            if element.tag != "span":
                continue
            field_name, _, field_type = element.text().strip().partition(": ")
            visibility = "pub"
            if internal:
                visible = re.search(
                    r"(?m)^\s*(pub(?:\([^)]+\))?)\s+" + re.escape(field_name) + r"\s*:",
                    signature,
                )
                visibility = visible[1] if visible else ""
            if anchor.startswith("variant."):
                field_name = anchor.split(".")[1] + "." + field_name
            fields.append({"name": field_name, "type": field_type, "visibility": visibility,
                           "description": following_docs(element), "line": 0,
                           **deprecation(element)})
        elif anchor.startswith("variant.") and anchor.count(".") == 1:
            variants.append({"name": anchor.split(".", 1)[1], "description": following_docs(element),
                             **deprecation(element)})
        elif element.tag == "section" and anchor.startswith(("method.", "tymethod.", "associatedtype.", "associatedconstant.")):
            parent = element.parent
            trait_member = False
            while parent and parent.id != "main-content" and not parent.id.endswith("-list"):
                trait_member |= parent.has_class("methods")
                parent = parent.parent
            section = parent.id if parent else ""
            if section != "implementations-list" and not (
                kind == "trait" and section == "main-content" and trait_member
            ):
                continue
            heading = next((e for e in element.descendants() if e.has_class("code-header")), None)
            if heading is None:
                continue
            member = re.sub(r"-\d+$", "", anchor.split(".", 1)[1])
            signature_text = " ".join(heading.text().split())
            docs = following_docs(element)
            if anchor.startswith("associated"):
                fields.append({"name": member, "type": signature_text, "visibility": "pub",
                               "description": docs, **source_link(element.descendants()),
                               **deprecation(element)})
            else:
                entry = method_doc(member, signature_text, docs, anchor,
                                   source_link(element.descendants()))
                entry.update(deprecation(element))
                (constructors if member == "new" else methods).append(entry)
    sections = split_docs(description)
    return {"id": name, "name": name, "type": kind, "description": sections.get("description", ""),
            "signature": signature, "fields": fields, "constructors": constructors,
            "methods": methods, "enumConstants": variants, **extra_docs(sections),
            **deprecation(declaration), **location}


def export(doc_dir, package, crates, internal=False):
    packages = defaultdict(list)
    for crate in crates:
        root = doc_dir / crate
        links = {e.attrs.get("href", "") for e in Rustdoc(root / "all.html").root.descendants()
                 if e.tag == "a"}
        seen = set()
        for link in sorted(links, key=lambda value: (value.count("/"), value)):
            path = Path(link)
            matched = ITEM.fullmatch(path.name)
            if matched is None or path.is_absolute() or ".." in path.parts:
                continue
            kind, name = matched.groups()
            module = ".".join([crate, *path.parent.parts])
            entry = item_doc(root / path, kind, name, internal)
            if entry is None:
                continue
            definition = (entry["source"], entry["line"], kind, name)
            if definition in seen:
                continue
            seen.add(definition)
            entry["rustdoc"] = f"{crate}/{path.as_posix()}"
            packages[module].append(entry)
    return {"version": package["version"], "telegramApiVersion": package["telegramApiVersion"],
            "metadata": {"language": "Rust", "githubUrl": package["repository"], "sourcePath": "src"},
            "packages": [{"name": name, "items": sorted(items, key=lambda e: (e["name"], e["type"]))}
                         for name, items in sorted(packages.items())]}


def emit_yaml(value, indent=0):
    """Emit regular YAML with JSON-quoted scalars and plain string keys."""
    pad = " " * indent
    entries = value.items() if isinstance(value, dict) else (("-", item) for item in value)
    for key, item in entries:
        prefix = pad + (key + ":" if key != "-" else "-")
        if isinstance(item, (dict, list)) and item:
            yield prefix
            yield from emit_yaml(item, indent + 2)
        else:
            yield prefix + " " + json.dumps(item, ensure_ascii=False)


def audit(data):
    total, missing = 0, []
    total_params = described_params = total_returns = described_returns = 0
    for package in data["packages"]:
        for entry in package["items"]:
            location = f'{package["name"]}.{entry["name"]}'
            members = entry["methods"]
            if entry["type"] != "fn":
                members = [entry, *entry["fields"], *entry["constructors"],
                           *members, *entry["enumConstants"]]
            for member in members:
                total += 1
                if not member["description"].strip():
                    qualified = location
                    if member is not entry and entry["type"] != "fn":
                        qualified = f'{location}.{member["name"]}'
                    missing.append(qualified)
                for param in member.get("parameters", []):
                    if param["name"] != "self":
                        total_params += 1
                        described_params += bool(param["desc"])
                returns = member.get("returns")
                if returns and returns["type"] != "()":
                    total_returns += 1
                    described_returns += bool(returns["desc"])
    covered = total - len(missing)
    print(f"Описания элементов: {covered}/{total}.")
    print(f"Описания параметров: {described_params}/{total_params}.")
    print(f"Описания возвращаемых значений: {described_returns}/{total_returns}.")
    for location in missing[:45]:
        print(f"  {location}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--internal", action="store_true",
                        help="добавить внутренние элементы и записать internal.yaml по умолчанию")
    args = parser.parse_args()
    package = json.loads((ROOT / "package.json").read_text(encoding="utf-8"))
    schema_path = ROOT / "schema" / f'bot-api-{package["telegramApiVersion"]}.json'
    if json.loads(schema_path.read_text(encoding="utf-8"))["version"] != package["telegramApiVersion"]:
        raise SystemExit("Telegram API version differs between package.json and the API schema")
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--offline", "--locked", "--no-deps", "--format-version", "1"],
        cwd=ROOT, text=True,
    ))
    library = next(p for p in metadata["packages"] if p["manifest_path"] == str(ROOT / "Cargo.toml"))
    if library["version"] != package["version"] or library["repository"] != package["repository"]:
        raise SystemExit("Version or repository differs between package.json and Cargo.toml")
    env = dict(os.environ, RUSTDOCFLAGS=os.environ.get("RUSTDOCFLAGS", "") + " -D warnings -D missing-docs")
    command = ["cargo", "doc", "--locked", "--workspace", "--all-features", "--no-deps"]
    if args.internal:
        command.append("--document-private-items")
    subprocess.run(command, cwd=ROOT, env=env, check=True)
    doc_dir = Path(metadata["target_directory"]) / "doc"
    data = export(doc_dir, package, ("nyagram", "nyagram_macros"), args.internal)
    if not data["packages"]:
        raise SystemExit("rustdoc exported no public packages")
    output = (args.output or ROOT / "target/nyagram-docs" /
              ("internal.yaml" if args.internal else "api.yaml")).resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=output.parent, delete=False) as stream:
        temporary = Path(stream.name)
        try:
            for line in emit_yaml(data):
                stream.write(line + "\n")
            stream.close()
            temporary.chmod(0o644)
            temporary.replace(output)
        finally:
            temporary.unlink(missing_ok=True)
    audit(data)
    print(f"YAML: {output}")
    print(f"Rustdoc: {doc_dir / 'nyagram/index.html'}")


if __name__ == "__main__":
    main()
