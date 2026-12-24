#!/usr/bin/env python3
"""Build the Windows installer.

Run this with Python 3.11 for the app files, or Python 3.14 or newer to unpack
the default Pango packages.  It writes into build/windows-installer/ by default.  The stage must stay inside the repo so the
existing build/ rule in .gitignore keeps it out of commits.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
from pathlib import Path, PurePosixPath
from typing import Any, Mapping, Sequence


INSTALLER_DIR = Path(__file__).resolve().parent
REPO_ROOT = INSTALLER_DIR.parents[1]
DEFAULT_STAGE = REPO_ROOT / "build" / "windows-installer"
PRODUCT_FILE = INSTALLER_DIR / "product.json"
SETUP_ISS = INSTALLER_DIR / "setup.iss"
PANGO_PACKAGES_FILE = INSTALLER_DIR / "pango-packages.json"
PANGO_URL_BASE = "https://repo.msys2.org/mingw/ucrt64/"
DEFAULT_PANGO_CACHE = REPO_ROOT / "build" / "pango-cache"

WINSW_VERSION = "v2.12.0"
WINSW_URL = f"https://github.com/winsw/winsw/releases/download/{WINSW_VERSION}/WinSW.NET461.exe"
WINSW_SHA256 = "b5066b7bbdfba1293e5d15cda3caaea88fbeab35bd5b38c41c913d492aadfc4f"

PROGRAM_ARCHIVE_PATHS = (
    "app",
    "migrations",
    "translations",
    "setup.py",
    "LICENSE",
    "requirements.txt",
    "donate_hide_public.pem",
)

THIRD_PARTY_NOTICES = """THIRD-PARTY NOTICES

WinSW 2.12.0
Copyright (c) WinSW contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

Python 3.11
Copyright (c) Python Software Foundation.
Python is licensed under the Python Software Foundation License Version 2.
The full license is in python/LICENSE.txt in the installed program.
"""


class BuildError(RuntimeError):
    """A clear build failure for a developer."""


def load_product(path: Path | str = PRODUCT_FILE) -> dict[str, Any]:
    path = Path(path)
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except OSError as exc:
        raise BuildError(f"Could not read {path}.") from exc
    except json.JSONDecodeError as exc:
        raise BuildError(f"{path.name} is not valid JSON.") from exc
    if not isinstance(data, dict):
        raise BuildError(f"{path.name} must be a JSON object.")
    for key in ("name", "short_name", "version", "publisher"):
        if not isinstance(data.get(key), str) or not data[key].strip():
            raise BuildError(f"{path.name} is missing {key}.")
    port = data.get("default_port")
    if isinstance(port, bool) or not isinstance(port, int) or not (1 <= port <= 65535):
        raise BuildError(f"{path.name} has an invalid default_port.")
    return data


def _run(command: Sequence[str], cwd: Path | None = None, check: bool = True) -> subprocess.CompletedProcess:
    try:
        return subprocess.run(
            list(command),
            cwd=str(cwd) if cwd else None,
            check=check,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
    except FileNotFoundError as exc:
        raise BuildError(f"Required program was not found: {command[0]}.") from exc
    except subprocess.CalledProcessError as exc:
        detail = (exc.stderr or exc.stdout or "").strip().splitlines()
        message = detail[-1] if detail else f"exit code {exc.returncode}"
        raise BuildError(f"Command failed: {command[0]} - {message}") from exc


def _npm_command(*args: str) -> list[str]:
    npm = shutil.which("npm.cmd") or shutil.which("npm")
    if not npm:
        raise BuildError("npm was not found. Install Node.js first.")
    if os.name == "nt" and npm.lower().endswith((".cmd", ".bat")):
        return [os.environ.get("COMSPEC", "cmd.exe"), "/d", "/c", npm, *args]
    return [npm, *args]


def _uv_command() -> str:
    uv = shutil.which("uv")
    if not uv:
        raise BuildError("uv was not found. Install uv first.")
    return uv


def _iscc_command() -> str:
    iscc = shutil.which("iscc")
    if not iscc:
        raise BuildError("iscc was not found. Install Inno Setup 7.1 or newer.")
    return iscc


def ensure_stage_ignored(stage: Path | str = DEFAULT_STAGE, repo_root: Path | str = REPO_ROOT) -> None:
    stage = Path(stage).resolve()
    repo = Path(repo_root).resolve()
    if stage == repo:
        raise BuildError("The stage folder cannot be the repo root.")
    try:
        relative = stage.relative_to(repo)
    except ValueError as exc:
        raise BuildError("The stage folder must be inside the repo.") from exc
    result = subprocess.run(
        ["git", "check-ignore", "-q", "--", str(relative).replace("\\", "/")],
        cwd=str(repo),
        check=False,
    )
    if result.returncode != 0:
        raise BuildError(f"The stage folder is not git-ignored: {relative}")


def make_clean_stage(stage: Path | str = DEFAULT_STAGE, repo_root: Path | str = REPO_ROOT) -> Path:
    stage = Path(stage).resolve()
    ensure_stage_ignored(stage, repo_root)
    if stage.exists():
        shutil.rmtree(stage)
    for name in ("program", "python", "service"):
        (stage / name).mkdir(parents=True, exist_ok=True)
    return stage


def _python_base_prefix(found_python: Path) -> Path:
    result = _run(
        [str(found_python), "-c", "import sys; print(sys.base_prefix)"],
        cwd=REPO_ROOT,
    )
    lines = [line.strip() for line in result.stdout.splitlines() if line.strip()]
    if not lines:
        raise BuildError("Could not find the Python base folder.")
    base = Path(lines[-1])
    if not (base / "python.exe").is_file():
        raise BuildError(f"Python base folder is not usable: {base}")
    return base


def copy_python(stage: Path | str = DEFAULT_STAGE) -> Path:
    """Copy the relocatable uv Python 3.11 runtime (without test/GUI parts)."""
    stage = Path(stage)
    uv = _uv_command()
    result = _run([uv, "python", "find", "3.11"], cwd=REPO_ROOT)
    lines = [line.strip() for line in result.stdout.splitlines() if line.strip()]
    if not lines:
        raise BuildError("uv did not return a Python 3.11 path.")
    found_python = Path(lines[-1])
    if not found_python.is_file():
        raise BuildError(f"uv returned a missing Python: {found_python}")
    base = _python_base_prefix(found_python)
    destination = stage / "python"
    if destination.exists():
        shutil.rmtree(destination)

    def ignore(directory: str, names: list[str]) -> set[str]:
        rel = Path(directory).relative_to(base)
        ignored: set[str] = set()
        if rel == Path("."):
            ignored.update({"tcl", "include", "libs"})
        elif rel == Path("Lib"):
            ignored.update({"test", "idlelib", "tkinter", "turtledemo", "turtle.py"})
        elif rel == Path("DLLs"):
            ignored.update(
                name
                for name in names
                if "_test" in name.lower()
                or name.lower() == "_tkinter.pyd"
                or (name.lower().startswith(("tcl", "tk")) and name.lower().endswith(".dll"))
            )
        return ignored

    shutil.copytree(base, destination, ignore=ignore)
    if not (destination / "python.exe").is_file():
        raise BuildError("The copied Python runtime has no python.exe.")
    return destination


def install_requirements(stage: Path | str = DEFAULT_STAGE) -> None:
    stage = Path(stage)
    uv = _uv_command()
    python = stage / "python" / "python.exe"
    if not python.is_file():
        raise BuildError("Copy Python before installing requirements.")
    _run(
        [
            uv,
            "pip",
            "install",
            "--python",
            str(python),
            "--break-system-packages",
            "-r",
            "requirements.txt",
        ],
        cwd=REPO_ROOT,
    )


def build_frontend(stage: Path | str = DEFAULT_STAGE, repo_root: Path | str = REPO_ROOT) -> None:
    """Build CSS, JS, and vendor files in a temp copy, then copy them into stage."""
    stage = Path(stage)
    repo = Path(repo_root)
    stage.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="frontend-", dir=str(stage.parent)) as temp_name:
        temp = Path(temp_name)
        for name in ("package.json", "package-lock.json", "tailwind.config.js", "postcss.config.js"):
            shutil.copy2(repo / name, temp / name)
        (temp / "scripts").mkdir()
        for name in ("copy-vendor.mjs", "build-js.mjs"):
            shutil.copy2(repo / "scripts" / name, temp / "scripts" / name)
        (temp / "app").mkdir()
        shutil.copytree(repo / "app" / "static", temp / "app" / "static")
        shutil.copytree(repo / "app" / "templates", temp / "app" / "templates")

        _run(_npm_command("ci"), cwd=temp)
        _run(_npm_command("run", "build:docker"), cwd=temp)

        for name in ("dist", "vendor"):
            source = temp / "app" / "static" / name
            if not source.is_dir():
                raise BuildError(f"The frontend build did not make app/static/{name}.")
            destination = stage / "program" / "app" / "static" / name
            if destination.exists():
                shutil.rmtree(destination)
            shutil.copytree(source, destination)
    return None


def _extract_program_archive(data: bytes, destination: Path) -> None:
    destination.mkdir(parents=True, exist_ok=True)
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:") as archive:
        members = archive.getmembers()
        for member in members:
            name = Path(member.name)
            if name.is_absolute() or ".." in name.parts:
                raise BuildError(f"Unsafe path in git archive: {member.name}")
        try:
            archive.extractall(destination, filter="data")
        except TypeError:
            archive.extractall(destination)


def copy_program(stage: Path | str = DEFAULT_STAGE, repo_root: Path | str = REPO_ROOT) -> None:
    """Copy only runtime program files from HEAD, plus server.py and product.json."""
    stage = Path(stage)
    repo = Path(repo_root)
    result = subprocess.run(
        ["git", "archive", "--format=tar", "HEAD", "--", *PROGRAM_ARCHIVE_PATHS],
        cwd=str(repo),
        check=False,
        capture_output=True,
    )
    if result.returncode != 0:
        detail = result.stderr.decode("utf-8", "replace").strip()
        raise BuildError(f"git archive failed: {detail or 'unknown error'}")
    _extract_program_archive(result.stdout, stage / "program")
    for name in ("server.py", "product.json"):
        source = INSTALLER_DIR / name
        if not source.is_file():
            raise BuildError(f"Missing {source}.")
        shutil.copy2(source, stage / "program" / name)


def compile_translations(stage: Path | str = DEFAULT_STAGE) -> None:
    stage = Path(stage)
    translations = stage / "program" / "translations"
    if not translations.is_dir():
        raise BuildError("Copy the program before compiling translations.")
    pybabel = stage / "python" / "Scripts" / "pybabel.exe"
    if pybabel.is_file():
        command = [str(pybabel), "compile", "-d", str(translations)]
    else:
        command = [str(stage / "python" / "python.exe"), "-X", "utf8", "-m", "babel.messages.frontend", "compile", "-d", str(translations)]
    # Match the Dockerfile: compile what is valid and do not fail on catalog warnings.
    result = subprocess.run(command, cwd=str(REPO_ROOT), check=False, capture_output=True, text=True)
    if result.returncode != 0:
        print("Warning: some translations could not be compiled.", file=sys.stderr)


def download_winsw(stage: Path | str = DEFAULT_STAGE, product: Mapping[str, Any] | None = None) -> Path:
    if not WINSW_SHA256.strip():
        raise BuildError(
            "WINSW_SHA256 is empty. Set it in scripts/windows-installer/build.py before building."
        )
    stage = Path(stage)
    product = product or load_product()
    service = stage / "service"
    service.mkdir(parents=True, exist_ok=True)
    output = service / f"{product['short_name']}.exe"
    request = urllib.request.Request(WINSW_URL, headers={"User-Agent": "time-and-billing-installer-build"})
    digest = hashlib.sha256()
    try:
        with urllib.request.urlopen(request, timeout=60) as response, output.open("wb") as handle:
            while True:
                block = response.read(1024 * 1024)
                if not block:
                    break
                digest.update(block)
                handle.write(block)
    except Exception as exc:
        output.unlink(missing_ok=True)
        raise BuildError(f"Could not download WinSW: {exc}") from exc
    actual = digest.hexdigest().lower()
    expected = WINSW_SHA256.strip().lower()
    if actual != expected:
        output.unlink(missing_ok=True)
        raise BuildError(f"WinSW SHA-256 did not match. Expected {expected}, got {actual}.")
    return output


def load_pango_packages(path: Path | str = PANGO_PACKAGES_FILE) -> list[dict[str, str]]:
    path = Path(path)
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except OSError as exc:
        raise BuildError(f"Could not read {path}.") from exc
    except json.JSONDecodeError as exc:
        raise BuildError(f"{path.name} is not valid JSON.") from exc
    if not isinstance(data, list) or not data:
        raise BuildError(f"{path.name} must be a non-empty JSON list.")
    packages: list[dict[str, str]] = []
    for index, item in enumerate(data, start=1):
        if not isinstance(item, dict):
            raise BuildError(f"{path.name} item {index} must be a JSON object.")
        required = ("NAME", "VERSION", "FILENAME", "SHA256SUM", "license")
        for key in required:
            if not isinstance(item.get(key), str) or not item[key].strip():
                raise BuildError(f"{path.name} item {index} is missing {key}.")
        filename = item["FILENAME"].strip()
        if Path(filename).name != filename or not filename.lower().endswith(".tar.zst"):
            raise BuildError(f"{path.name} item {index} has an invalid FILENAME.")
        checksum = item["SHA256SUM"].strip().lower()
        if len(checksum) != 64 or any(char not in "0123456789abcdef" for char in checksum):
            raise BuildError(f"{path.name} item {index} has an invalid SHA256SUM.")
        packages.append({key: item[key].strip() for key in required})
    return packages


def _require_pango_zstd() -> None:
    if sys.version_info < (3, 14) or "zst" not in getattr(tarfile.TarFile, "OPEN_METH", {}):
        raise BuildError("Pango packages need Python 3.14 or newer for .tar.zst support.")


def _open_pango_archive(path: Path):
    _require_pango_zstd()
    return tarfile.open(path, mode="r:zst")


def download_pango_package(
    package: Mapping[str, Any], cache_dir: Path | str = DEFAULT_PANGO_CACHE
) -> Path:
    cache = Path(cache_dir)
    cache.mkdir(parents=True, exist_ok=True)
    filename = str(package["FILENAME"])
    output = cache / filename
    expected = str(package["SHA256SUM"]).lower()
    if output.is_file() and file_sha256(output).lower() == expected:
        return output
    url = PANGO_URL_BASE + filename.replace("~", "%7E")
    request = urllib.request.Request(url, headers={"User-Agent": "time-and-billing-installer-build"})
    temporary = output.with_name(output.name + ".part")
    digest = hashlib.sha256()
    try:
        with urllib.request.urlopen(request, timeout=60) as response, temporary.open("wb") as handle:
            while True:
                block = response.read(1024 * 1024)
                if not block:
                    break
                digest.update(block)
                handle.write(block)
    except Exception as exc:
        temporary.unlink(missing_ok=True)
        raise BuildError(f"Could not download {package['NAME']}: {exc}") from exc
    actual = digest.hexdigest().lower()
    if actual != expected:
        temporary.unlink(missing_ok=True)
        raise BuildError(f"{package['NAME']} SHA-256 did not match. Expected {expected}, got {actual}.")
    os.replace(temporary, output)
    return output


def extract_pango_dlls(archives: Sequence[Path], destination: Path | str) -> list[Path]:
    destination = Path(destination)
    if destination.exists():
        shutil.rmtree(destination)
    destination.mkdir(parents=True)
    extracted: list[Path] = []
    for archive_path in archives:
        with _open_pango_archive(Path(archive_path)) as archive:
            for member in archive:
                name = PurePosixPath(member.name)
                if not member.isfile() or len(name.parts) != 3:
                    continue
                if name.parts[0] != "ucrt64" or name.parts[1] != "bin" or name.suffix.lower() != ".dll":
                    continue
                stream = archive.extractfile(member)
                if stream is None:
                    continue
                target = destination / name.name
                with stream, target.open("wb") as handle:
                    shutil.copyfileobj(stream, handle)
                extracted.append(target)
    if not extracted:
        raise BuildError("No Pango DLL files were found in the pinned packages.")
    return extracted


def fetch_pango(
    stage: Path | str = DEFAULT_STAGE, cache_dir: Path | str = DEFAULT_PANGO_CACHE
) -> list[Path]:
    _require_pango_zstd()
    packages = load_pango_packages()
    archives = [download_pango_package(package, cache_dir) for package in packages]
    return extract_pango_dlls(archives, Path(stage) / "pango")


def write_notices(stage: Path | str = DEFAULT_STAGE) -> Path:
    path = Path(stage) / "THIRD-PARTY-NOTICES"
    lines = [THIRD_PARTY_NOTICES.rstrip(), "", "Pango DLLs (MSYS2 UCRT64 packages):"]
    for package in load_pango_packages():
        lines.append(f"{package['NAME']} {package['VERSION']} - {package['license']}")
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return path


def copy_pango(stage: Path | str, source_dir: Path | str) -> None:
    stage = Path(stage)
    source = Path(source_dir)
    if not source.is_dir():
        raise BuildError(f"Pango folder was not found: {source}")
    destination = stage / "pango"
    if destination.exists():
        shutil.rmtree(destination)
    destination.mkdir(parents=True)
    copied = 0
    for path in source.iterdir():
        if path.is_file() and path.suffix.lower() == ".dll":
            shutil.copy2(path, destination / path.name)
            copied += 1
    if copied == 0:
        raise BuildError(f"No DLL files were found in {source}.")


def _inno_define(name: str, value: str | int) -> str:
    return f"/D{name}={value}"


def compile_installer(
    stage: Path | str = DEFAULT_STAGE,
    product: Mapping[str, Any] | None = None,
    setup_iss: Path | str = SETUP_ISS,
    repo_root: Path | str = REPO_ROOT,
    fast: bool = False,
) -> Path:
    stage = Path(stage).resolve()
    product = product or load_product()
    setup_iss = Path(setup_iss).resolve()
    iscc = _iscc_command()
    output = stage / f"{product['short_name']}-Setup-{product['version']}.exe"
    command = [
        iscc,
        _inno_define("ProductName", product["name"]),
        _inno_define("ShortName", product["short_name"]),
        _inno_define("Version", product["version"]),
        _inno_define("Publisher", product["publisher"]),
        _inno_define("DefaultPort", int(product["default_port"])),
        _inno_define("StageDir", str(stage)),
        _inno_define("OutputDir", str(stage)),
    ]
    if fast:
        command.append(_inno_define("Fast", 1))
    command.append(str(setup_iss))
    _run(command, cwd=Path(repo_root))
    if not output.is_file():
        raise BuildError(f"iscc finished but did not write {output}.")
    return output


def file_sha256(path: Path | str) -> str:
    digest = hashlib.sha256()
    with Path(path).open("rb") as handle:
        for block in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def print_result(path: Path | str) -> None:
    path = Path(path).resolve()
    print(f"Installer: {path}")
    print(f"Size: {path.stat().st_size} bytes")
    print(f"SHA-256: {file_sha256(path)}")


def build(
    stage: Path | str = DEFAULT_STAGE,
    pango: Path | str | None = None,
    no_pango: bool = False,
    fast: bool = False,
) -> Path:
    if pango and no_pango:
        raise BuildError("Use either --pango or --no-pango, not both.")
    if not WINSW_SHA256.strip():
        raise BuildError(
            "WINSW_SHA256 is empty. Set it in scripts/windows-installer/build.py before building."
        )
    product = load_product()
    stage = make_clean_stage(stage)
    copy_python(stage)
    install_requirements(stage)
    copy_program(stage)
    build_frontend(stage)
    compile_translations(stage)
    download_winsw(stage, product)
    write_notices(stage)
    if pango:
        copy_pango(stage, pango)
    elif not no_pango:
        fetch_pango(stage)
    output = compile_installer(stage, product, fast=fast)
    print_result(output)
    return output


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Build the Windows installer")
    pango_group = parser.add_mutually_exclusive_group()
    pango_group.add_argument("--pango", metavar="DIR", help="folder with Pango DLLs to include for PDFs")
    pango_group.add_argument("--no-pango", action="store_true", help="build without Pango DLLs")
    parser.add_argument("--fast", action="store_true", help="use fast compression for test builds")
    args = parser.parse_args(argv)
    try:
        build(pango=args.pango, no_pango=args.no_pango, fast=args.fast)
    except BuildError as exc:
        print(f"Build failed: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
