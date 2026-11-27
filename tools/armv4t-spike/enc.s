.syntax unified
.thumb
.thumb_func
.thumb
.globl tf
tf:
  bl  far_thumb      @ BL, same state
  blx far_thumb      @ BLX imm (ARMv5 in ARM state)
  b   far_thumb      @ T1 B? out of range?
far_thumb:
  bx  lr
