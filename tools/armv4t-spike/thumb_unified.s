	.text
	.syntax unified
	.thumb
	.thumb_func
	.global tfar2
tfar2:
	bl text_far2
	b.w text_far2
