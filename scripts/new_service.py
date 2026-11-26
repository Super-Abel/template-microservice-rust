"""Copy templates/service to services/<name> and rename every crate of the layer set."""

from __future__ import annotations

import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TEMPLATE = ROOT / "templates" / "service"
# templates/service/crates/{domain,application,infrastructure,api} keep their folder
# name: the crate *key* in Cargo.toml stays `domain`, only the package is renamed.
CRATES = ("domain", "application", "infrastructure", "api")
_TEMPLATE_COPY = "COPY templates ./templates\n"


def main() -> None:
    if len(sys.argv) != 2 or not _is_valid(sys.argv[1]):
        sys.stderr.write("usage: python scripts/new_service.py billing\n")
        raise SystemExit(1)
    name = sys.argv[1]
    code = name.split("-", maxsplit=1)[0]
    module = name.replace("-", "_")
    destination = ROOT / "services" / name
    if destination.exists():
        sys.stderr.write(f"{destination} already exists\n")
        raise SystemExit(1)
    if not (TEMPLATE / "crates" / "domain").is_dir():
        sys.stderr.write("templates/service is not a per-layer crate layout\n")
        raise SystemExit(1)
    shutil.copytree(TEMPLATE, destination, ignore=shutil.ignore_patterns("target"))
    for path in destination.rglob("*"):
        if not path.is_file():
            continue
        text = path.read_text(encoding="utf-8")
        if path.name == "Dockerfile":
            text = text.replace(
                _TEMPLATE_COPY,
                f"{_TEMPLATE_COPY}COPY services/{name} ./services/{name}\n",
            )
        # `/template/` keeps its slash: `COPY templates ./templates` must survive.
        updated = (
            text.replace("svc_template", module)
            .replace("svc-template", name)
            .replace("/template/", f"/{code}/")
        )
        if updated != text:
            path.write_text(updated, encoding="utf-8", newline="\n")
    packages = ", ".join(f"{name}-{crate}" for crate in CRATES)
    _declare_member(name)
    sys.stdout.write(
        f"created services/{name} (bins {name}, {name}-worker; crates {packages}).\n"
        "Next: add api and worker entries in deploy/compose/compose.yml, then run "
        f"cargo test -p {name} and cargo clippy -p {name} --all-targets -- -D warnings.\n"
    )


def _declare_member(name: str) -> None:
    # Cargo rejects a member glob matching nothing, so each service adds its own two lines.
    workspace = ROOT / "Cargo.toml"
    current = workspace.read_text(encoding="utf-8")
    if f'"services/{name}"' in current:
        return
    lines = current.splitlines(keepends=True)
    start = next((i for i, line in enumerate(lines) if line.strip() == "members = ["), None)
    if start is None:
        sys.stderr.write("root Cargo.toml has no members array\n")
        raise SystemExit(1)
    end = next(i for i in range(start + 1, len(lines)) if lines[i].strip() == "]")
    lines.insert(end, f'    "services/{name}",\n')
    lines.insert(end + 1, f'    "services/{name}/crates/*",\n')
    workspace.write_text("".join(lines), encoding="utf-8", newline="\n")


def _is_valid(name: str) -> bool:
    return name.islower() and name.replace("-", "").isalnum() and "--" not in name


if __name__ == "__main__":
    main()
