#!/usr/bin/env python3
"""Build the Time Will Bill setup files.

Commands:
  python packaging/build.py windows [--version V] [--binary PATH] [--standin]
  python packaging/build.py linux --arch amd64|arm64|all [--version V] [--binary PATH] [--standin]
  python packaging/build.py macos --arch arm64|x64 [--version V] [--binary PATH] [--standin]

When crates/server exists, its twb-server package is built. Until then, the
small stand-in under packaging/standin is built. --binary uses a ready program
file. --standin always builds the stand-in.
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import shutil
import subprocess
import sys
import tarfile
from pathlib import Path

PACKAGING_DIR = Path(__file__).resolve().parent
ROOT = PACKAGING_DIR.parent
BUILD_DIR = PACKAGING_DIR / "build"
DIST_DIR = PACKAGING_DIR / "dist"
TARGET_DIR = ROOT / "target" / "packaging"
JOBS = "6"

LINUX_TRIPLES = {
    "amd64": "x86_64-unknown-linux-gnu",
    "arm64": "aarch64-unknown-linux-gnu",
}
MACOS_TRIPLES = {
    "arm64": "aarch64-apple-darwin",
    "x64": "x86_64-apple-darwin",
    "x86_64": "x86_64-apple-darwin",
}


class BuildError(RuntimeError):
    pass


def load_product() -> dict:
    path = PACKAGING_DIR / "product.json"
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        raise BuildError(f"Cannot read {path}: {exc}") from exc
    for key in ("name", "short_name", "binary", "version", "publisher", "default_port"):
        if key not in data:
            raise BuildError(f"product.json is missing {key}.")
    return data


def clean_version(version: str) -> str:
    text = str(version).strip()
    if not text or any(ch not in "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ._+-" for ch in text):
        raise BuildError(f"Invalid version: {version!r}")
    return text


def tool(name: str, env_name: str | None = None) -> str:
    if env_name and os.environ.get(env_name):
        return os.environ[env_name]
    found = shutil.which(name)
    if not found:
        raise BuildError(f"{name} was not found on PATH.")
    return found


def run(command: list[str], env: dict | None = None, cwd: Path | None = None) -> None:
    print("+", " ".join(str(part) for part in command))
    result = subprocess.run(command, env=env, cwd=str(cwd) if cwd else None)
    if result.returncode != 0:
        raise BuildError(f"Command failed with exit code {result.returncode}: {command[0]}")


def reset_dir(path: Path) -> Path:
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True, exist_ok=True)
    return path


def copy_file(source: Path, target: Path, mode: int | None = None) -> None:
    if not source.is_file():
        raise BuildError(f"Missing file: {source}")
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, target)
    if mode is not None:
        target.chmod(mode)


def target_arch(target: str) -> str:
    if target.startswith("x86_64"):
        return "x86_64"
    if target.startswith("aarch64") or target.startswith("arm64"):
        return "aarch64"
    return platform.machine().lower()


def cargo_command(manifest: Path, target: str, package: list[str], env: dict) -> Path:
    cargo = tool("cargo")
    target_is_linux = target.endswith("-unknown-linux-gnu")
    use_zig = False
    override = os.environ.get("TWB_USE_ZIGBUILD")
    if override is not None:
        use_zig = override not in ("", "0", "false", "no")
    elif target_is_linux:
        if platform.system() != "Linux":
            use_zig = True
        elif target_arch(target) != platform.machine().lower():
            use_zig = True

    if use_zig:
        tool("zig")
        tool("cargo-zigbuild")
        command = [cargo, "zigbuild"]
        target_arg = f"{target}.2.28"
    else:
        command = [cargo, "build"]
        target_arg = target
    command += [
        "--release",
        "--manifest-path",
        str(manifest),
        "--target",
        target_arg,
        "-j",
        JOBS,
    ]
    command += package
    run(command, env=env, cwd=ROOT)
    return target_arg


def find_binary(target: str, binary_name: str) -> Path:
    file_name = f"{binary_name}.exe" if "windows" in target else binary_name
    expected = TARGET_DIR / target / "release" / file_name
    if expected.is_file():
        return expected
    matches = [
        path
        for path in TARGET_DIR.glob(f"*/release/{file_name}")
        if path.parent.parent.name.startswith(target)
    ]
    if matches:
        return max(matches, key=lambda p: p.stat().st_mtime)
    raise BuildError(f"Built program not found: {expected}")


def build_program(target: str, version: str, args: argparse.Namespace) -> Path:
    if args.binary:
        binary = Path(args.binary).resolve()
        if not binary.is_file():
            raise BuildError(f"--binary file not found: {binary}")
        return binary

    env = dict(os.environ)
    env["CARGO_TARGET_DIR"] = str(TARGET_DIR)

    real_server = (ROOT / "Cargo.toml").is_file() and (ROOT / "crates" / "server" / "Cargo.toml").is_file()
    if real_server and not args.standin:
        manifest = ROOT / "Cargo.toml"
        package = ["-p", "twb-server"]
        binary_name = "twb"
    else:
        manifest = PACKAGING_DIR / "standin" / "Cargo.toml"
        package = []
        binary_name = "twb"
        env["TWB_BUILD_VERSION"] = version

    cargo_command(manifest, target, package, env)
    return find_binary(target, binary_name)


def find_iscc() -> str:
    if os.environ.get("ISCC"):
        return os.environ["ISCC"]
    found = shutil.which("iscc")
    if found:
        return found
    for candidate in (
        r"C:\Program Files (x86)\Inno Setup 7\ISCC.exe",
        r"C:\Program Files\Inno Setup 7\ISCC.exe",
        r"C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
        r"C:\Program Files\Inno Setup 6\ISCC.exe",
    ):
        if Path(candidate).is_file():
            return candidate
    raise BuildError("iscc was not found. Install Inno Setup 6 or 7.")


def build_windows(product: dict, version: str, args: argparse.Namespace) -> list[Path]:
    if platform.system() != "Windows":
        raise BuildError("The Windows setup file can only be built on Windows.")
    target = "x86_64-pc-windows-msvc"
    twb = build_program(target, version, args)

    env = dict(os.environ)
    env["CARGO_TARGET_DIR"] = str(TARGET_DIR)
    service_manifest = PACKAGING_DIR / "windows" / "service" / "Cargo.toml"
    run(
        [
            tool("cargo"),
            "build",
            "--release",
            "--manifest-path",
            str(service_manifest),
            "--target",
            target,
            "-j",
            JOBS,
        ],
        env=env,
        cwd=ROOT,
    )
    service = TARGET_DIR / target / "release" / "twb-service.exe"
    if not service.is_file():
        raise BuildError(f"Service program not found: {service}")

    work = reset_dir(BUILD_DIR / "windows")
    stage = work / "stage"
    stage.mkdir(parents=True, exist_ok=True)
    copy_file(twb, stage / "twb.exe")
    copy_file(service, stage / "twb-service.exe")
    copy_file(ROOT / "LICENSE", stage / "LICENSE")

    DIST_DIR.mkdir(parents=True, exist_ok=True)
    iscc = find_iscc()
    output = DIST_DIR / f"{product['short_name']}-{version}-windows-x64-setup.exe"
    command = [
        iscc,
        f"/DProductName={product['name']}",
        f"/DShortName={product['short_name']}",
        f"/DVersion={version}",
        f"/DPublisher={product['publisher']}",
        f"/DDefaultPort={int(product['default_port'])}",
        f"/DStageDir={stage}",
        f"/DOutputDir={DIST_DIR}",
        str(PACKAGING_DIR / "windows" / "TimeWillBill.iss"),
    ]
    run(command, cwd=ROOT)
    if not output.is_file():
        raise BuildError(f"iscc finished but did not write {output}")
    shutil.rmtree(work, ignore_errors=True)
    print(f"Made {output}")
    return [output]


def yaml_quote(text: str) -> str:
    return '"' + str(text).replace("\\", "\\\\").replace('"', '\\"') + '"'


def nfpm_config(product: dict, version: str, arch: str, rootfs: Path, work: Path, config_path: Path) -> None:
    files = [
        (rootfs / "usr" / "bin" / "twb", "/usr/bin/twb", "0755"),
        (rootfs / "usr" / "bin" / "twb-configure", "/usr/bin/twb-configure", "0755"),
        (rootfs / "lib" / "systemd" / "system" / "twb.service", "/lib/systemd/system/twb.service", "0644"),
    ]
    docs_dir = rootfs / "usr" / "share" / "doc" / "twb"
    if docs_dir.is_dir():
        for doc in sorted(docs_dir.iterdir()):
            if doc.is_file():
                files.append((doc, f"/usr/share/doc/twb/{doc.name}", "0644"))
    lines = [
        "name: twb",
        f"arch: {arch}",
        "platform: linux",
        f"version: {yaml_quote(version)}",
        'release: "1"',
        "section: web",
        "priority: optional",
        f"maintainer: {yaml_quote(product['publisher'])}",
        f"description: {yaml_quote(product['name'] + ' - time tracking and billing')}",
        f"vendor: {yaml_quote(product['publisher'])}",
        "license: GPL-3.0-only",
        "contents:",
    ]
    for source, dest, mode in files:
        lines += [
            f"  - src: {yaml_quote(source.as_posix())}",
            f"    dst: {yaml_quote(dest)}",
            "    file_info:",
            f"      mode: {mode}",
            "      owner: root",
            "      group: root",
        ]
    scripts_dir = PACKAGING_DIR / "linux" / "scripts"
    lines += [
        "scripts:",
        f"  preinstall: {yaml_quote((scripts_dir / 'preinstall.sh').as_posix())}",
        f"  postinstall: {yaml_quote((scripts_dir / 'postinstall.sh').as_posix())}",
        f"  preremove: {yaml_quote((scripts_dir / 'preremove.sh').as_posix())}",
        f"  postremove: {yaml_quote((scripts_dir / 'postremove.sh').as_posix())}",
        "overrides:",
        "  deb:",
        "    depends:",
        "      - libc6",
        "  rpm:",
        "    depends:",
        "      - glibc",
        "",
    ]
    config_path.write_text("\n".join(lines), encoding="utf-8")


def tar_add(archive: tarfile.TarFile, source: Path, arcname: str, mode: int) -> None:
    info = archive.gettarinfo(str(source), arcname=arcname)
    info.mode = mode
    info.uid = 0
    info.gid = 0
    info.uname = "root"
    info.gname = "root"
    with source.open("rb") as handle:
        archive.addfile(info, handle)


def tar_add_dir(archive: tarfile.TarFile, arcname: str) -> None:
    info = tarfile.TarInfo(arcname)
    info.type = tarfile.DIRTYPE
    info.mode = 0o755
    info.uid = 0
    info.gid = 0
    info.uname = "root"
    info.gname = "root"
    archive.addfile(info)


def make_tarball(product: dict, version: str, arch_label: str, rootfs: Path, work: Path) -> Path:
    folder_name = f"{product['short_name']}-{version}-linux-{arch_label}"
    tar_root = reset_dir(work / "tar") / folder_name
    tar_root.mkdir(parents=True, exist_ok=True)
    copy_file(rootfs / "usr" / "bin" / "twb", tar_root / "twb", 0o755)
    copy_file(PACKAGING_DIR / "linux" / "twb-configure.sh", tar_root / "twb-configure", 0o755)
    copy_file(PACKAGING_DIR / "linux" / "install.sh", tar_root / "install.sh", 0o755)
    copy_file(PACKAGING_DIR / "linux" / "twb.service", tar_root / "twb.service", 0o644)
    copy_file(ROOT / "LICENSE", tar_root / "LICENSE", 0o644)
    docs = tar_root / "docs"
    docs.mkdir(parents=True, exist_ok=True)
    for name in ("GUIDE-RENTED-SERVER.md", "GUIDE-OFFICE-TUNNEL.md"):
        copy_file(PACKAGING_DIR / "linux" / name, docs / name, 0o644)

    output = DIST_DIR / f"{product['short_name']}-{version}-linux-{arch_label}.tar.gz"
    with tarfile.open(output, "w:gz") as archive:
        tar_add_dir(archive, folder_name)
        tar_add_dir(archive, f"{folder_name}/docs")
        tar_add(archive, tar_root / "twb", f"{folder_name}/twb", 0o755)
        tar_add(archive, tar_root / "twb-configure", f"{folder_name}/twb-configure", 0o755)
        tar_add(archive, tar_root / "install.sh", f"{folder_name}/install.sh", 0o755)
        tar_add(archive, tar_root / "twb.service", f"{folder_name}/twb.service", 0o644)
        tar_add(archive, tar_root / "LICENSE", f"{folder_name}/LICENSE", 0o644)
        for name in ("GUIDE-RENTED-SERVER.md", "GUIDE-OFFICE-TUNNEL.md"):
            tar_add(archive, docs / name, f"{folder_name}/docs/{name}", 0o644)
    return output


def build_linux(product: dict, version: str, args: argparse.Namespace) -> list[Path]:
    archs = ["amd64", "arm64"] if args.arch == "all" else [args.arch]
    nfpm = tool("nfpm")
    DIST_DIR.mkdir(parents=True, exist_ok=True)
    outputs: list[Path] = []
    for arch_label in archs:
        if arch_label not in LINUX_TRIPLES:
            raise BuildError(f"Unknown Linux architecture: {arch_label}")
        target = LINUX_TRIPLES[arch_label]
        twb = build_program(target, version, args)

        work = reset_dir(BUILD_DIR / "linux" / arch_label)
        rootfs = work / "root"
        copy_file(twb, rootfs / "usr" / "bin" / "twb", 0o755)
        copy_file(PACKAGING_DIR / "linux" / "twb-configure.sh", rootfs / "usr" / "bin" / "twb-configure", 0o755)
        copy_file(PACKAGING_DIR / "linux" / "twb.service", rootfs / "lib" / "systemd" / "system" / "twb.service", 0o644)
        docs = rootfs / "usr" / "share" / "doc" / "twb"
        copy_file(PACKAGING_DIR / "linux" / "GUIDE-RENTED-SERVER.md", docs / "GUIDE-RENTED-SERVER.md", 0o644)
        copy_file(PACKAGING_DIR / "linux" / "GUIDE-OFFICE-TUNNEL.md", docs / "GUIDE-OFFICE-TUNNEL.md", 0o644)
        copy_file(ROOT / "LICENSE", docs / "LICENSE", 0o644)

        config = work / "nfpm.yaml"
        nfpm_config(product, version, arch_label, rootfs, work, config)
        for packager, suffix in (("deb", "deb"), ("rpm", "rpm")):
            output = DIST_DIR / f"{product['short_name']}-{version}-linux-{arch_label}.{suffix}"
            run([nfpm, "package", "--config", str(config), "--packager", packager, "--target", str(output)])
            if not output.is_file():
                raise BuildError(f"nfpm did not write {output}")
            outputs.append(output)

        tarball = make_tarball(product, version, arch_label, rootfs, work)
        outputs.append(tarball)
        shutil.rmtree(work, ignore_errors=True)
        for item in outputs:
            print(f"Made {item}")
    return outputs


def plist_escape(text: str) -> str:
    return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def macos_info_plist(product: dict, version: str) -> str:
    bundle_id = product["macos_bundle_id"]
    name = plist_escape(product["name"])
    return f"""<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleExecutable</key>
  <string>TimeWillBill</string>
  <key>CFBundleIdentifier</key>
  <string>{bundle_id}</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>{name}</string>
  <key>CFBundleDisplayName</key>
  <string>{name}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>{version}</string>
  <key>CFBundleVersion</key>
  <string>{version}</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>LSUIElement</key>
  <true/>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
"""


def macos_launchagent_plist(product: dict) -> str:
    bundle_id = product["macos_bundle_id"]
    return f"""<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{bundle_id}</string>
  <key>ProgramArguments</key>
  <array>
    <string>/Applications/Time Will Bill.app/Contents/MacOS/TimeWillBill</string>
    <string>--background</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <true/>
  <key>ThrottleInterval</key>
  <integer>10</integer>
  <key>ProcessType</key>
  <string>Background</string>
</dict>
</plist>
"""


def build_macos(product: dict, version: str, args: argparse.Namespace) -> list[Path]:
    if platform.system() != "Darwin":
        raise BuildError("The macOS package can only be built on macOS.")
    arch_label = "x64" if args.arch in ("x64", "x86_64") else args.arch
    if arch_label not in MACOS_TRIPLES:
        raise BuildError(f"Unknown macOS architecture: {args.arch}")
    target = MACOS_TRIPLES[arch_label]
    twb = build_program(target, version, args)

    env = dict(os.environ)
    env["CARGO_TARGET_DIR"] = str(TARGET_DIR)
    launcher_manifest = PACKAGING_DIR / "macos" / "launcher" / "Cargo.toml"
    run(
        [
            tool("cargo"),
            "build",
            "--release",
            "--manifest-path",
            str(launcher_manifest),
            "--target",
            target,
            "-j",
            JOBS,
        ],
        env=env,
        cwd=ROOT,
    )
    launcher = find_binary(target, "twb-launcher")
    if not launcher.is_file():
        raise BuildError(f"Launcher not found: {launcher}")

    work = reset_dir(BUILD_DIR / "macos" / arch_label)
    root = work / "root"
    app = root / "Applications" / "Time Will Bill.app"
    copy_file(launcher, app / "Contents" / "MacOS" / "TimeWillBill", 0o755)
    copy_file(twb, app / "Contents" / "MacOS" / "twb", 0o755)
    copy_file(ROOT / "LICENSE", app / "Contents" / "Resources" / "LICENSE", 0o644)
    (app / "Contents" / "Info.plist").write_text(macos_info_plist(product, version), encoding="utf-8")
    agent_dir = root / "Library" / "LaunchAgents"
    agent_dir.mkdir(parents=True, exist_ok=True)
    (agent_dir / f"{product['macos_bundle_id']}.plist").write_text(
        macos_launchagent_plist(product), encoding="utf-8"
    )

    scripts = work / "pkg-scripts"
    scripts.mkdir(parents=True, exist_ok=True)
    for name in ("preinstall", "postinstall"):
        copy_file(PACKAGING_DIR / "macos" / "pkg-scripts" / name, scripts / name, 0o755)

    DIST_DIR.mkdir(parents=True, exist_ok=True)
    output = DIST_DIR / f"{product['short_name']}-{version}-macos-{arch_label}.pkg"
    pkgbuild = tool("pkgbuild")
    run(
        [
            pkgbuild,
            "--root",
            str(root),
            "--scripts",
            str(scripts),
            "--identifier",
            product["macos_bundle_id"],
            "--version",
            version,
            "--install-location",
            "/",
            str(output),
        ],
        cwd=ROOT,
    )
    if not output.is_file():
        raise BuildError(f"pkgbuild did not write {output}")
    shutil.rmtree(work, ignore_errors=True)
    print(f"Made {output}")
    return [output]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Build Time Will Bill setup files.")
    sub = parser.add_subparsers(dest="command", required=True)

    for name in ("windows", "linux", "macos"):
        cmd = sub.add_parser(name)
        cmd.add_argument("--version", default="")
        cmd.add_argument("--binary", default="")
        cmd.add_argument("--standin", action="store_true")
        if name == "linux":
            cmd.add_argument("--arch", choices=["amd64", "arm64", "all"], default="amd64")
        if name == "macos":
            cmd.add_argument("--arch", choices=["arm64", "x64", "x86_64"], required=True)

    args = parser.parse_args(argv)
    product = load_product()
    version = clean_version(args.version or product["version"])
    try:
        if args.command == "windows":
            build_windows(product, version, args)
        elif args.command == "linux":
            build_linux(product, version, args)
        else:
            build_macos(product, version, args)
    except BuildError as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
