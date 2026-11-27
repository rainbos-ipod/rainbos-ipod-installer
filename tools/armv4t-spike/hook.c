/*
 * hook.c -- minimal freestanding hook for the 4G mono osos.
 * One function, one data word (plus the neighbours needed to force every
 * relocation class a hand-rolled linker must resolve).
 */

/* An existing routine inside osos, at a known absolute address. Bound at link
 * time by --defsym so no object for it is needed. */
extern int  osos_sprintf(char *buf, const char *fmt, ...);
extern int  osos_helper(int n);

/* the one data word */
unsigned int hook_marker = 0xC0FFEE11u;

/* address of the data word, exported so the pointer needs a relocation too */
unsigned int *const hook_marker_ptr = &hook_marker;

int hook_local(int n)
{
    return n * 3 + 7;
}

/* the hook itself: state read, a far call, a near call, a conditional branch */
int hook_entry(int n)
{
    int r;

    *hook_marker_ptr = (unsigned int)n ^ hook_marker;
    if (n > 100)
        r = osos_sprintf(0, 0);      /* far, cross-state call */
    else
        r = hook_local(n + 1);       /* near, same object */
    return r + osos_helper(n);       /* far call into stock osos */
}

/* tail call: a tail-position branch, which links as JUMP24 not CALL */
int hook_tail(int n)
{
    return osos_helper(n);
}

/* absolute-address materialisation: does the compiler reach for ARMv6 MOVW/MOVT? */
int (*const hook_entry_ptr)(int) = hook_entry;
unsigned int hook_target_addr(void)
{
    return (unsigned int)&hook_marker + (unsigned int)hook_entry;
}
