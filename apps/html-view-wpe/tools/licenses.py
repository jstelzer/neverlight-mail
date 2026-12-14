"""The helper's dependency licenses (licenses.toml) against uv.lock, and into its SBOM.

    licenses.py check            every package in uv.lock is in licenses.toml at its version
    licenses.py fill SBOM.json   writes each component's license into uv's CycloneDX export

Standard library only, no network: the release's SBOM step and check-security
run it with the system's python3.
"""

import json
import sys
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
LOCK = HERE / "uv.lock"
TABLE = HERE / "licenses.toml"


def locked() -> dict[str, str]:
    """uv.lock's packages from a registry (not the helper itself): name to version."""
    with LOCK.open("rb") as f:
        lock = tomllib.load(f)
    return {p["name"]: p["version"] for p in lock["package"] if "registry" in p.get("source", {})}


def table() -> dict[str, dict[str, str]]:
    with TABLE.open("rb") as f:
        return tomllib.load(f)


def problems(packages: dict[str, str], licenses: dict[str, dict[str, str]]) -> list[str]:
    """What's wrong between uv.lock's packages and the table, as sentences; none when they agree."""
    found = []
    for name, version in sorted(packages.items()):
        entry = licenses.get(name)
        if entry is None:
            found.append(f"{name} {version} is in uv.lock but not in licenses.toml")
        elif entry.get("version") != version:
            found.append(
                f"{name} is {version} in uv.lock but {entry.get('version')} in licenses.toml:"
                " read its license again at the new version"
            )
        elif not entry.get("license"):
            found.append(f"{name} has no license in licenses.toml")
    found += [
        f"{name} is in licenses.toml but not in uv.lock"
        for name in sorted(licenses.keys() - packages.keys())
    ]
    return found


def fill(sbom: dict, licenses: dict[str, dict[str, str]]) -> list[str]:
    """Sets each component's license from the table; returns the components it couldn't."""
    missing = []
    for component in sbom.get("components", []):
        entry = licenses.get(component.get("name", ""))
        if entry is None or entry.get("version") != component.get("version"):
            missing.append(f"{component.get('name')} {component.get('version')}")
            continue
        component["licenses"] = [{"expression": entry["license"]}]
    return missing


def main(args: list[str]) -> int:
    match args:
        case ["check"]:
            found = problems(locked(), table())
            for problem in found:
                print(f"licenses: {problem}", file=sys.stderr)
            if not found:
                print(f"licenses: all {len(locked())} packages in uv.lock have their license")
            return 1 if found else 0
        case ["fill", path]:
            file = Path(path)
            sbom = json.loads(file.read_text())
            missing = fill(sbom, table())
            if missing:
                print(f"licenses: no license for {', '.join(missing)}", file=sys.stderr)
                return 1
            file.write_text(json.dumps(sbom, indent=2) + "\n")
            return 0
        case _:
            print(__doc__, file=sys.stderr)
            return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
