#!/usr/bin/env python3
"""Cross-platform Cargo CI cache helper (Python 3 stdlib only, hardware-agnostic).

Subcommands:
  restore-mtime [target_dir]
      Restores file modification times from git committer timestamps so Cargo skips
      recompiling unchanged crates across fresh CI runners. When <target_dir>/.ci_cache_sha
      exists and names a reachable commit, any path changed between that commit and HEAD
      is left at current wall-clock time so cherry-picked, rebased, or reverted edits
      always recompile.

  prune <target_dir> [cargo_home]
      Removes incremental caches, doc/example/tmp/packaging staging folders, PDB/dSYM
      debug symbol artifacts inside <target_dir>, and <cargo_home>/registry/src before
      uploading the CI cache. Records GITHUB_SHA into <target_dir>/.ci_cache_sha when set.
"""
from __future__ import annotations

import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

SHA_FILE = ".ci_cache_sha"


def git_changed_since(base_sha: str, repo_root: Path) -> set[str] | None:
    check = subprocess.run(
        ["git", "-c", "core.quotepath=false", "cat-file", "-e", f"{base_sha}^{{commit}}"],
        cwd=repo_root,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    if check.returncode != 0:
        return None
    diff = subprocess.run(
        ["git", "-c", "core.quotepath=false", "diff", "--name-only", base_sha, "HEAD"],
        cwd=repo_root,
        capture_output=True,
        check=True,
    )
    text = diff.stdout.decode("utf-8", errors="surrogateescape")
    return {line.rstrip("\r") for line in text.split("\n") if line.rstrip("\r")}


def restore_mtime(target_dir: Path | None) -> int:
    t0 = time.monotonic()
    repo_root = Path(
        subprocess.run(
            ["git", "rev-parse", "--show-toplevel"],
            capture_output=True,
            check=True,
        )
        .stdout.decode("utf-8", errors="surrogateescape")
        .strip()
    )

    changed: set[str] = set()
    cache_mtime: float | None = None
    cached_sha: str | None = None
    if target_dir is not None:
        sha_path = target_dir / SHA_FILE
        if not sha_path.is_file():
            elapsed_ms = (time.monotonic() - t0) * 1000.0
            print(f"restore-mtime: no cache stamp at {sha_path} (cold cache), skipped in {elapsed_ms:.0f} ms")
            return 0
        cache_mtime = sha_path.stat().st_mtime
        cached_sha = sha_path.read_text(encoding="utf-8", errors="ignore").strip()
        if not cached_sha:
            print(f"restore-mtime: empty cache stamp at {sha_path}, leaving current mtimes")
            return 0
        diff_set = git_changed_since(cached_sha, repo_root)
        if diff_set is None:
            print(f"restore-mtime: cached commit {cached_sha} not in git history, leaving current mtimes")
            return 0
        changed = diff_set

    proc = subprocess.run(
        [
            "git",
            "-c",
            "core.quotepath=false",
            "log",
            "-m",
            "--format=%x1e%ct",
            "--name-only",
            "--no-renames",
        ],
        cwd=repo_root,
        capture_output=True,
        check=True,
    )
    out = proc.stdout.decode("utf-8", errors="surrogateescape")

    mtimes: dict[str, int] = {}
    cur_ts: int | None = None
    for raw_line in out.split("\n"):
        line = raw_line.rstrip("\r")
        if not line:
            continue
        if line[0] == "\x1e":
            try:
                cur_ts = int(line[1:])
            except ValueError:
                cur_ts = None
            continue
        if cur_ts is not None and line not in mtimes:
            mtimes[line] = cur_ts

    stamped = 0
    touched_changed = 0
    now = time.time()
    fresh_ts = max(now, cache_mtime + 2.0) if cache_mtime is not None else now
    for rel, ts in mtimes.items():
        p = repo_root / rel
        if p.is_symlink() or not p.is_file():
            continue
        try:
            if rel in changed:
                os.utime(p, (fresh_ts, fresh_ts))
                touched_changed += 1
            else:
                adj_ts = min(float(ts), cache_mtime - 2.0) if cache_mtime is not None else float(ts)
                os.utime(p, (adj_ts, adj_ts))
                stamped += 1
        except OSError:
            pass

    def git_path(name: str) -> Path | None:
        rp = subprocess.run(
            ["git", "rev-parse", "--git-path", name],
            cwd=repo_root,
            capture_output=True,
        )
        if rp.returncode != 0:
            return None
        p = Path(rp.stdout.decode("utf-8", errors="surrogateescape").strip())
        return p if p.is_absolute() else (repo_root / p)

    if cache_mtime is not None and cached_sha is not None:
        head_proc = subprocess.run(
            ["git", "rev-parse", "HEAD"],
            cwd=repo_root,
            capture_output=True,
        )
        head_sha = head_proc.stdout.decode("utf-8", errors="ignore").strip() if head_proc.returncode == 0 else ""
        head_file = git_path("HEAD")
        git_files = [p for p in (head_file, git_path("index"), git_path("packed-refs")) if p is not None]
        if head_file is not None and head_file.is_file():
            head_text = head_file.read_text(encoding="utf-8", errors="ignore").strip()
            if head_text.startswith("ref: "):
                ref_p = git_path(head_text[5:].strip())
                if ref_p is not None:
                    git_files.append(ref_p)
        if head_sha and cached_sha == head_sha and not changed:
            # Exact commit match: clamp git metadata below Cargo's earliest build/*/output timestamp
            # and HEAD's committer timestamp so build scripts watching HEAD/index do not re-run.
            ct_proc = subprocess.run(
                ["git", "show", "-s", "--format=%ct", "HEAD"],
                cwd=repo_root,
                capture_output=True,
            )
            head_commit_ts: float | None = None
            if ct_proc.returncode == 0:
                try:
                    head_commit_ts = float(ct_proc.stdout.decode("utf-8", errors="ignore").strip())
                except ValueError:
                    head_commit_ts = None
            cap_candidates = [cache_mtime - 2.0]
            if head_commit_ts is not None:
                cap_candidates.append(head_commit_ts)
            if target_dir is not None and target_dir.is_dir():
                for root, dirs, files in os.walk(target_dir, followlinks=False):
                    if "output" in files and os.path.basename(os.path.dirname(root)) == "build":
                        try:
                            cap_candidates.append(os.path.getmtime(os.path.join(root, "output")) - 2.0)
                        except OSError:
                            pass
            git_cap = min(cap_candidates)
            for gf in git_files:
                if gf.is_file() and not gf.is_symlink():
                    try:
                        if gf.stat().st_mtime > git_cap:
                            os.utime(gf, (git_cap, git_cap))
                    except OSError:
                        pass
        elif head_file is not None and head_file.is_file() and not head_file.is_symlink():
            # Different commit (even with empty file diff, e.g. empty commit or revert): keep HEAD
            # newer than the restored cache so build scripts watching HEAD always refresh.
            try:
                if head_file.stat().st_mtime < fresh_ts:
                    os.utime(head_file, (fresh_ts, fresh_ts))
            except OSError:
                pass

    elapsed_ms = (time.monotonic() - t0) * 1000.0
    print(
        f"restore-mtime: stamped {stamped} unchanged files, kept {touched_changed} changed files fresh in {elapsed_ms:.0f} ms"
    )
    return 0


def dir_size(path: Path) -> int:
    total = 0
    for root, dirs, files in os.walk(path, followlinks=False):
        for name in files:
            fp = os.path.join(root, name)
            try:
                if not os.path.islink(fp):
                    total += os.path.getsize(fp)
            except OSError:
                pass
    return total


def remove_path(path: Path) -> None:
    try:
        if path.is_symlink() or path.is_file():
            path.unlink(missing_ok=True)
        elif path.is_dir():
            shutil.rmtree(path, ignore_errors=True)
    except OSError:
        pass


def prune(target_dir: Path, cargo_home: Path | None) -> int:
    if not target_dir.exists():
        print(f"prune: {target_dir} does not exist, nothing to prune")
        return 0

    for name in ("doc", "examples", "tmp", "macos-package", "android-stage"):
        remove_path(target_dir / name)

    # Remove incremental directories inside target/<profile> and target/<triple>/<profile>.
    for root, dirs, files in os.walk(target_dir, topdown=True, followlinks=False):
        root_path = Path(root)
        keep_dirs = []
        for d in dirs:
            dp = root_path / d
            if d == "incremental" or d.endswith(".dSYM"):
                remove_path(dp)
            else:
                keep_dirs.append(d)
        dirs[:] = keep_dirs
        for f in files:
            if f.endswith(".pdb"):
                remove_path(root_path / f)

    if cargo_home is not None:
        remove_path(cargo_home / "registry" / "src")

    sha = os.environ.get("GITHUB_SHA", "").strip()
    sha_path = target_dir / SHA_FILE
    if sha:
        sha_path.write_text(f"{sha}\n", encoding="utf-8")
    else:
        sha_path.unlink(missing_ok=True)

    size_mib = dir_size(target_dir) / (1024.0 * 1024.0)
    print(f"prune: {target_dir} remaining size = {size_mib:.1f} MiB")
    return 0


def main(argv: list[str]) -> int:
    if len(argv) < 2:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    cmd = argv[1]
    if cmd == "restore-mtime":
        target = Path(argv[2]) if len(argv) >= 3 else None
        return restore_mtime(target)
    if cmd == "prune":
        if len(argv) < 3:
            print("Usage: ci_cache_prep.py prune <target_dir> [cargo_home]", file=sys.stderr)
            return 2
        target = Path(argv[2])
        cargo_home = Path(argv[3]) if len(argv) >= 4 else None
        return prune(target, cargo_home)
    print(f"Unknown command: {cmd}", file=sys.stderr)
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
