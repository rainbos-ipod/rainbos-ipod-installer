.syntax unified
.thumb
.thumb_func
.thumb
.tfun:
bl arm_fn
bl thumb_fn
b thumb_fn
.arm
.afun:
bl arm_fn
b arm_fn
bx lr
