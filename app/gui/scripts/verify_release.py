#!/usr/bin/env python3
"""Kmusic 交付验证：一条命令跑完全套检查，输出 ASCII 汇总表 + 退出码。

用法（项目根目录）：
    python app/gui/scripts/verify_release.py            # 全套（含 package_gui.bat 重建）
    python app/gui/scripts/verify_release.py --skip-build  # 跳过打包（前端/exe 已就绪时）

设计约定：
- 所有子进程输出用 UTF-8 捕获（PYTHONIOENCODING/PYTHONUTF8），解码用 errors=replace；
  汇总表只用 ASCII 标签，规避 Windows 控制台 GBK/UTF-8 乱码与 PowerShell 管道坑。
- 路径全部相对项目根（由本文件位置推导），不硬编码机器路径。
- md5 对数动态生成（遍历前端目录），不写死 11 对。
- 任一项 FAIL 则整体 exit 1；不含任何联网 / 发版动作。
"""

import argparse
import hashlib
import os
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "demo"))
sys.path.insert(0, str(ROOT / "demo" / "tools"))
import common as C
import clean_run as CR

ENV = dict(os.environ)
ENV["PYTHONIOENCODING"] = "utf-8"
ENV["PYTHONUTF8"] = "1"

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace", line_buffering=True)
except AttributeError:
    pass

RESULTS = []


def run(cmd, timeout=900):
    """返回 (returncode, stdout+stderr 文本)，文本一律 UTF-8 安全解码。

    不用 capture_output：Windows 上孙进程继承 stdout/stderr 管道时，
    subprocess.run 超时后的无超时 communicate() 会永久阻塞。这里把输出落到
    临时文件，超时用 taskkill /F /T 杀整棵进程树。
    """
    tmp = ROOT / ".workbuddy" / "tmp"
    tmp.mkdir(parents=True, exist_ok=True)
    # 长检查（build / cargo / run_all / preview）输出落临时文件，主进程在
    # record 前完全静默；打一行开始提示让等待可见，结束时该项结果照常入表。
    print("  [run] " + " ".join(str(c) for c in cmd)[:100] + " ...", flush=True)
    tag = "%d-%d" % (os.getpid(), int(time.time() * 1000))
    out = tmp / ("verify-out-%s.txt" % tag)
    err = tmp / ("verify-err-%s.txt" % tag)
    timed_out = False
    try:
        with open(out, "wb") as fo, open(err, "wb") as fe:
            p = subprocess.Popen(cmd, cwd=ROOT, env=ENV, stdout=fo, stderr=fe)
            try:
                rc = p.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                C.kill_tree(p)
                rc = -1
                timed_out = True
            except Exception:
                C.kill_tree(p)
                raise
        chunks = []
        for path in (out, err):
            try:
                chunks.append(path.read_bytes().decode("utf-8", "replace"))
            except OSError:
                pass
        text = "".join(chunks)
        if timed_out:
            text += "\nTIMEOUT after %ds" % timeout
        return rc, text
    except OSError as e:
        return -1, str(e)
    finally:
        for path in (out, err):
            try:
                path.unlink()
            except OSError:
                pass


def md5(path):
    h = hashlib.md5()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def record(name, ok, detail):
    RESULTS.append((name, bool(ok), detail))
    flag = "PASS" if ok else "FAIL"
    print(f"  {name:<34} {flag}  {detail}")


def check_versions():
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    m = re.search(r'^version\s*=\s*"([^"]+)"', text, re.M)
    cargo = m.group(1) if m else ""
    text = (ROOT / "app/gui/tauri.conf.json").read_text(encoding="utf-8")
    m = re.search(r'"version"\s*:\s*"([^"]+)"', text)
    tauri = m.group(1) if m else ""
    # 内部树校验 VERSION.md；公开树不含该文档，跳过此源。
    version_md = ROOT / "VERSION.md"
    doc = ""
    if version_md.is_file():
        text = version_md.read_text(encoding="utf-8")
        m = re.search(r"\|\s*当前版本\s*\|\s*\*\*v?([0-9.]+)\*\*", text)
        doc = m.group(1) if m else ""
    # 第 5 校验源：随包 README 真源（check_md5() 保证其拷贝到 dist/README.md）。
    text = (ROOT / "tools/dist_readme.md").read_text(encoding="utf-8")
    m = re.search(r"当前版本：\*\*v?([0-9.]+)\*\*", text)
    dist_readme = m.group(1) if m else ""
    # 同步校验发布说明首行版本（与 CI quality-gate 同口径）。
    note_path = ROOT / "release-note.md"
    first_line = note_path.read_text(encoding="utf-8").splitlines()[0] if note_path.is_file() else ""
    m = re.search(r"\bv?(\d+\.\d+\.\d+)\b", first_line)
    note = m.group(1) if m else ""
    # CLI 不再随 dist 发布，但仍在 target/release 构建供 demo / 版本探针使用。
    rc, out = run([str(ROOT / "target/release/mt-cli.exe"), "--version"])
    cli = ""
    m = re.search(r"v?(\d+\.\d+\.\d+)", out)
    if m:
        cli = m.group(1)
    sources = [cargo, tauri, dist_readme, cli]
    if version_md.is_file():
        sources.append(doc)
    if note_path.is_file():
        sources.append(note)
    ok = bool(cargo) and all(v == cargo for v in sources)
    record("version consistency", ok,
           f"Cargo={cargo} tauri={tauri} VERSION={doc} dist_readme={dist_readme} "
           f"release_note={note} CLI={cli}")
    return cargo


def check_cargo_test():
    rc, out = run(["cargo", "test", "-p", "mt-core", "-p", "mt-gui"])
    counts = [int(n) for n in re.findall(r"test result: ok\. (\d+) passed", out)]
    nonzero = [n for n in counts if n]
    failed = bool(re.search(r"test result: FAILED", out)) or rc != 0
    ok = not failed and bool(nonzero)
    detail = " + ".join(str(n) for n in nonzero[:2]) if nonzero else "no tests parsed"
    record("cargo test (mt-core + mt-gui)", ok, f"{detail} passed")


def check_syntax():
    js = [ROOT / "app/gui/frontend" / n for n in ("core.js", "app.js", "radix.js")]
    for f in js:
        rc, out = run(["node", "--check", str(f)])
        if rc != 0:
            record(f"node --check {f.name}", False, out.strip()[:120])
            return
    rc, out = run([sys.executable, "-m", "py_compile",
                   str(ROOT / "demo/tools/gen_preview.py")])
    record("node --check x3 + py_compile", rc == 0,
           "3 JS files + gen_preview.py OK" if rc == 0 else out.strip()[:120])


def check_i18n():
    rc, out = run([sys.executable, str(ROOT / "app/gui/scripts/check_i18n.py")])
    ok = rc == 0 and "RESULT PASS" in out
    m = re.search(r"(\d+) 条", out)
    record("i18n check", ok, f"{m.group(1) if m else '?'} keys" if ok else out.strip()[:120])


def check_build(skip):
    if skip:
        record("package_gui.bat", True, "SKIPPED (--skip-build)")
        return
    rc, out = run(["cmd.exe", "/c", str(ROOT / "tools/package_gui.bat")])
    ok = rc == 0 and "Done." in out
    record("package_gui.bat", ok, "build + copy + mirror Done" if ok else out.strip()[:160])


def check_demo():
    rc, out = run([sys.executable, str(ROOT / "demo/run_all.py"), "--all"])
    cases = re.findall(r"^\s{2}(\S+)\s+(OK|FAIL)\s*$", out, re.M)
    fails = [name for name, status in cases if status == "FAIL"]
    ok = rc == 0 and bool(cases) and not fails
    detail = f"{len(cases)} cases OK / 0 FAIL" if ok else f"FAIL: {','.join(fails) or 'parse error'}"
    record("demo/run_all.py --all", ok, detail)


def check_preview():
    rc, out = run([sys.executable, str(ROOT / "demo/tools/run_preview.py")])
    npass = out.count("PASS |")
    nfail = out.count("FAIL |")
    sizes = re.findall(r"窗口尺寸 (\d+x\d+)", out)
    ok = rc == 0 and npass > 0 and nfail == 0 and "ALL PASS" in out
    detail = f"{npass} PASS / {nfail} FAIL; sizes={','.join(sizes) if sizes else '?'}"
    record("run_preview.py (3 sizes)", ok, detail)


def check_compact_bare():
    """真视口 <860px / <640px 紧凑回归（v1.4.8）：验证作用域不误伤回收站 / 播放列表。"""
    rc, out = run([sys.executable, str(ROOT / "demo/tools/check_compact_bare.py")])
    npass = out.count("PASS |")
    nfail = out.count("FAIL |")
    ok = rc == 0 and npass > 0 and nfail == 0 and "ALL PASS" in out
    record("check_compact_bare.py (real viewports)", ok, f"{npass} PASS / {nfail} FAIL")


def check_md5():
    src = ROOT / "app/gui/frontend"
    dst = ROOT / "dist/frontend"
    pairs = []
    for f in sorted(src.rglob("*")):
        if f.is_file():
            rel = f.relative_to(src)
            target = dst / rel
            if target.exists():
                pairs.append((f, target, str(rel).replace("\\", "/")))
    pairs += [
        (ROOT / "target/release/mt-gui.exe", ROOT / "dist/kmusic.exe", "mt-gui.exe->kmusic.exe"),
        (ROOT / "tools/dist_readme.md", ROOT / "dist/README.md", "dist_readme.md->README.md"),
    ]
    bad = []
    for a, b, label in pairs:
        try:
            if md5(a) != md5(b):
                bad.append(label)
        except OSError:
            bad.append(label)
    ok = bool(pairs) and not bad
    record("md5 pairs (dynamic)", ok,
           f"{len(pairs) - len(bad)}/{len(pairs)} pairs" if ok else f"MISMATCH: {','.join(bad)}")


def check_assert_refs():
    """断言引用反查：静态比对断言引用的产品符号与前端实际（v0.20.2 新增）。

    把「改产品删了符号、断言没跟上」的发现点从 run_preview 跑 FAIL 前移到
    静态扫描；脚本与判定语义见 demo/tools/check_assert_refs.py。
    """
    script = ROOT / "demo" / "tools" / "check_assert_refs.py"
    if not script.is_file():
        record("demo assert-ref check", False, "missing demo/tools/check_assert_refs.py")
        return
    rc, out = run([sys.executable, str(script)])
    m = re.search(r"SUMMARY: (.+)", out)
    ok = rc == 0
    record("demo assert-ref check", ok,
           m.group(1).strip() if m else out.strip().splitlines()[-1][:120])


def main():
    ap = argparse.ArgumentParser(description="Kmusic release verification")
    ap.add_argument("--skip-build", action="store_true",
                    help="skip package_gui.bat (use when exe/frontend already built)")
    args = ap.parse_args()

    print("=" * 62)
    print("Kmusic release verification   (all checks local, no publish)")
    print("=" * 62)
    # v0.18.7：先重建产物再校验版本，避免改号后首跑读到旧 target/release/mt-cli.exe 假 FAIL。
    check_build(args.skip_build)
    check_versions()
    check_cargo_test()
    check_syntax()
    check_i18n()
    check_demo()
    check_preview()
    check_compact_bare()
    check_assert_refs()
    check_md5()
    CR.auto_clean(keep=2)
    passed = sum(1 for _, ok, _ in RESULTS if ok)
    print("-" * 62)
    print(f"RESULT: {'PASS' if passed == len(RESULTS) else 'FAIL'}  ({passed}/{len(RESULTS)} checks)")
    return 0 if passed == len(RESULTS) else 1


if __name__ == "__main__":
    sys.exit(main())
