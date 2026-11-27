	.text
	.arm
	.global g
g:
	movw r0, #0x8000
	movt r0, #0x1035
	bx lr
