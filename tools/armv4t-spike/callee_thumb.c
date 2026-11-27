/* compiled -mthumb: cross-state callee and a cross-state caller back into ARM code */
extern int hook_entry(int n);          /* ARM object */
extern unsigned int hook_marker;       /* ARM object's data */

int thumb_fn(int n)
{
    if (n & 1)
        return hook_entry(n) + (int)hook_marker;  /* Thumb -> ARM call */
    return n - 2;
}

int thumb_tail(int n)
{
    return thumb_fn(n);                          /* same-state tail branch */
}

int thumb_tail_arm(int n)
{
    return hook_entry(n);                        /* cross-state tail branch */
}
