import subprocess, pathlib, struct
T = """.syntax unified
.thumb
.thumb_func
.globl tf
tf:
  bl  tgt
  .space {pad}, 0
tgt:
  .thumb_func
  bx  lr
"""
def ok(d, cpu="arm7tdmi"):
    s = pathlib.Path(f"enc-probe/b{cpu}_{d:x}.s"); s.write_text(T.format(pad=d-6))
    r = subprocess.run(["/usr/bin/clang","--target=armv4t-none-eabi","-mcpu="+cpu,"-c",str(s),"-o",str(s.with_suffix(".o"))],capture_output=True,text=True)
    return r.returncode == 0
for cpu in ("arm7tdmi","arm926ej-s"):
    lo, hi = 0x100, 0x4000000
    while lo + 8 < hi:
        mid = (lo + hi) // 8 * 8
        if ok(mid, cpu): lo = mid
        else: hi = mid
    print(f"{cpu}: largest accepted forward Thumb BL distance = {lo:#x} ({lo}) ; {hi:#x} refused")
