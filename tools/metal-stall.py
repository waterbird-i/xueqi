"""macOS 隔离试跑。传入 .app，故意耗尽双缓冲，验证主线程仍能处理事件。"""
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def run(app):
    root = Path(tempfile.mkdtemp(prefix="xueqi-drawable-")).resolve()
    print(root, flush=True)
    for part in ["work", "home", "tmp", "profile", "captures"]:
        (root / part).mkdir()
    plan = dict(fixedDesktop=True, skipFirstRun=True, seed=38298, prelude=6,
                passive=True, recordFrames=True, duration=4, actions=[])
    (root / "work/plan.json").write_text(json.dumps(plan))
    env = dict(HOME=root / "home", CFFIXED_USER_HOME=root / "home", TMPDIR=root / "tmp",
               XQ_LAB=root, XQ_RENDERER="metal", XQ_STALL_PROBE=1)
    command = ["open", "-n", "-g", "--stderr", str(root / "stderr")]
    for key, value in env.items():
        command.extend(["--env", f"{key}={value}"])
    subprocess.run(command + [str(app), "--args", "--lab", str(root),
                              "--scenario", "plan.json"], check=True)
    for _ in range(160):
        time.sleep(.1)
        if any(json.loads(line)["event"] == "exit" for p in root.glob("events-*")
               for line in p.read_text().splitlines() if line.endswith("}")):
            break
    else:
        raise RuntimeError("试跑未正常结束")
    log = [line.split() for line in (root / "stderr").read_text().splitlines()]
    assert ["XQ_RELEASE", "1"] in log, "未能暂扣可用缓冲"
    _, start, end, main = max((row for row in log if row[:1] == ["XQ_WAIT"]),
                              key=lambda x: float(x[2]) - float(x[1]))
    start, end = float(start), float(end)
    ticks = [float(row[1]) for row in log if row[:1] == ["XQ_BEAT"]
             and start < float(row[1]) < end]
    beats = [start, *ticks, end]
    gap = max(b - a for a, b in zip(beats, beats[1:]))
    print(f"等待 {(end-start)*1000:.2f} ms，主线程取缓冲 {main}，"
          f"等待期间心跳 {len(ticks)} 次，最长间隔 {gap*1000:.2f} ms")
    assert end - start > .5, "未复现缓冲等待"
    assert main == "0" and gap <= .05, "等待阻塞主线程"
    frames = list(map(json.loads, next(root.glob("frames-*")).read_text().splitlines()))
    stale = next(i for i, f in enumerate(frames) if f.get("rejected") == "timeout")
    assert any(f["accepted"] for f in frames[stale+1:]), \
        "旧帧必须被拒收，且后续提交必须恢复"


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(strict=True))
