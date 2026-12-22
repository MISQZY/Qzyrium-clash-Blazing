"""Verify shared desktop/Android asset parity and Android strings.xml integrity."""

from __future__ import annotations

import hashlib
from pathlib import Path
import re
import sys
import xml.etree.ElementTree as ET

REPO_ROOT = Path(__file__).resolve().parent.parent

SHARED_ASSET_PAIRS = [
    (
        "crates/qzyrium-gpui/assets/globe-land.png",
        "android/app/src/main/assets/globe-land.png",
    ),
    (
        "crates/qzyrium-gpui/assets/fonts/ScienceGothic-Variable.ttf",
        "android/app/src/main/res/font/science_gothic.ttf",
    ),
]

VALUES_EN = REPO_ROOT / "android/app/src/main/res/values/strings.xml"
VALUES_RU = REPO_ROOT / "android/app/src/main/res/values-ru/strings.xml"
JAVA_ROOT = REPO_ROOT / "android/app/src/main/java"

FORMAT_SPEC_RE = re.compile(r"%(?:\d+\$)?[sdf]")
VALID_PCT_RE = re.compile(r"%(?:%|(?:\d+\$)?[sdf])")
R_STRING_RE = re.compile(r"\bR\.string\.([A-Za-z0-9_]+)\b")
R_PLURALS_RE = re.compile(r"\bR\.plurals\.([A-Za-z0-9_]+)\b")


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def check_shared_assets(errors: list[str]) -> None:
    for rel_a, rel_b in SHARED_ASSET_PAIRS:
        path_a = REPO_ROOT / rel_a
        path_b = REPO_ROOT / rel_b
        if not path_a.is_file():
            errors.append(f"Missing shared asset: {rel_a}")
            continue
        if not path_b.is_file():
            errors.append(f"Missing shared asset: {rel_b}")
            continue
        sha_a = sha256_file(path_a)
        sha_b = sha256_file(path_b)
        if sha_a != sha_b:
            errors.append(
                f"Shared asset mismatch: {rel_a} ({sha_a[:12]}) != {rel_b} ({sha_b[:12]})"
            )


def check_escaping(label: str, text: str, formatted: bool, errors: list[str]) -> None:
    # Unescaped apostrophe check (outside outer double quotes)
    stripped = text
    is_quoted = len(stripped) >= 2 and stripped[0] == '"' and stripped[-1] == '"'
    if not is_quoted:
        for i, ch in enumerate(stripped):
            if ch == "'" and (i == 0 or stripped[i - 1] != "\\"):
                errors.append(f"Unescaped apostrophe in {label}: {text[:80]!r}")
                break
    # Bare '%' check when formatted
    if formatted:
        i = 0
        while i < len(text):
            if text[i] == "%":
                m = VALID_PCT_RE.match(text, i)
                if not m:
                    errors.append(f"Invalid bare '%' in formatted {label}: {text[:80]!r}")
                    break
                i = m.end()
            else:
                i += 1


def parse_strings_xml(
    path: Path, label: str, errors: list[str]
) -> tuple[dict[str, tuple[str, dict[str, str]]], dict[str, dict[str, str]]]:
    strings: dict[str, tuple[str, dict[str, str]]] = {}
    plurals: dict[str, dict[str, str]] = {}
    try:
        root = ET.parse(path).getroot()
    except ET.ParseError as exc:
        errors.append(f"XML parse error in {label}: {exc}")
        return strings, plurals

    for el in root:
        name = el.attrib.get("name", "")
        if not name:
            errors.append(f"Unnamed <{el.tag}> element in {label}")
            continue
        if el.tag == "string":
            if name in strings:
                errors.append(f"Duplicate <string name=\"{name}\"> in {label}")
            attrs = {k: v for k, v in el.attrib.items() if k != "name"}
            val = el.text or ""
            strings[name] = (val, attrs)
            formatted = attrs.get("formatted", "true").lower() != "false"
            check_escaping(f"{label}:string/{name}", val, formatted, errors)
        elif el.tag == "plurals":
            if name in plurals:
                errors.append(f"Duplicate <plurals name=\"{name}\"> in {label}")
            qty_map: dict[str, str] = {}
            for child in el:
                qty = child.attrib.get("quantity", "")
                if qty in qty_map:
                    errors.append(f"Duplicate quantity '{qty}' in {label}:plurals/{name}")
                cval = child.text or ""
                qty_map[qty] = cval
                check_escaping(f"{label}:plurals/{name}[{qty}]", cval, True, errors)
            plurals[name] = qty_map
    return strings, plurals


def format_specs(text: str) -> set[str]:
    # Strip escaped '%%' before extracting specifiers
    cleaned = text.replace("%%", "")
    return set(FORMAT_SPEC_RE.findall(cleaned))


def check_android_strings(errors: list[str]) -> None:
    en_strings, en_plurals = parse_strings_xml(VALUES_EN, "values/strings.xml", errors)
    ru_strings, ru_plurals = parse_strings_xml(VALUES_RU, "values-ru/strings.xml", errors)

    en_translatable = {
        k for k, (_, attrs) in en_strings.items() if attrs.get("translatable", "true").lower() != "false"
    }
    missing_in_ru = sorted(en_translatable - set(ru_strings))
    extra_in_ru = sorted(set(ru_strings) - en_translatable)
    for k in missing_in_ru:
        errors.append(f"Missing Russian translation for string/{k}")
    for k in extra_in_ru:
        errors.append(f"Orphan Russian translation for string/{k} (not in values/strings.xml)")

    for k in sorted(en_translatable & set(ru_strings)):
        en_val, en_attrs = en_strings[k]
        ru_val, ru_attrs = ru_strings[k]
        en_fmt = en_attrs.get("formatted", "true").lower() != "false"
        ru_fmt = ru_attrs.get("formatted", "true").lower() != "false"
        if en_fmt != ru_fmt:
            errors.append(f"formatted attribute mismatch for string/{k}: EN={en_fmt} RU={ru_fmt}")
        elif en_fmt:
            en_specs = format_specs(en_val)
            ru_specs = format_specs(ru_val)
            if en_specs != ru_specs:
                errors.append(
                    f"Format specifier mismatch for string/{k}: EN={sorted(en_specs)} RU={sorted(ru_specs)}"
                )

    missing_pl_ru = sorted(set(en_plurals) - set(ru_plurals))
    extra_pl_ru = sorted(set(ru_plurals) - set(en_plurals))
    for k in missing_pl_ru:
        errors.append(f"Missing Russian translation for plurals/{k}")
    for k in extra_pl_ru:
        errors.append(f"Orphan Russian translation for plurals/{k}")

    for k in sorted(set(en_plurals) & set(ru_plurals)):
        en_qty = en_plurals[k]
        ru_qty = ru_plurals[k]
        for req in ("one", "other"):
            if req not in en_qty:
                errors.append(f"EN plurals/{k} missing quantity '{req}'")
        for req in ("one", "few", "many", "other"):
            if req not in ru_qty:
                errors.append(f"RU plurals/{k} missing quantity '{req}'")
        en_specs = set().union(*(format_specs(v) for v in en_qty.values())) if en_qty else set()
        ru_specs = set().union(*(format_specs(v) for v in ru_qty.values())) if ru_qty else set()
        if en_specs != ru_specs:
            errors.append(
                f"Format specifier mismatch for plurals/{k}: EN={sorted(en_specs)} RU={sorted(ru_specs)}"
            )

    # Verify all R.string.* / R.plurals.* referenced in Android Kotlin sources exist
    for kt_file in sorted(JAVA_ROOT.rglob("*.kt")):
        rel = str(kt_file.relative_to(REPO_ROOT)).replace("\\", "/")
        text = kt_file.read_text(encoding="utf-8")
        for m in R_STRING_RE.finditer(text):
            key = m.group(1)
            if key not in en_strings:
                errors.append(f"Unresolved R.string.{key} in {rel}")
        for m in R_PLURALS_RE.finditer(text):
            key = m.group(1)
            if key not in en_plurals:
                errors.append(f"Unresolved R.plurals.{key} in {rel}")


def main() -> int:
    errors: list[str] = []
    check_shared_assets(errors)
    check_android_strings(errors)
    if errors:
        print(f"Asset/i18n check FAILED ({len(errors)} issue(s)):")
        for err in errors:
            print(f"  - {err}")
        return 1
    print("Asset/i18n check OK: shared assets match and Android strings.xml/plurals are valid.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
