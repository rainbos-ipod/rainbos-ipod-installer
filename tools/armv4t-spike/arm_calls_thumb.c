extern int thumb_fn(int n);            /* Thumb object */
int arm_call_thumb(int n) { return thumb_fn(n) + 1; }   /* ARM -> Thumb call */
int arm_const(void) { return 0x10358000; }              /* does it reach for MOVW/MOVT? */
unsigned arm_addr(void) { return (unsigned)&arm_const; }
