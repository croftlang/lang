/* Std.Random's between for both its adapters, written after each one's C,
   which gives the next 32 random bits from croft_random_next. */

/* A number from low to high, both included, with every one as likely: a
   draw below the threshold is thrown away, so the remainder has no bias.
   The checks on the port have already made sure low isn't above high. */
void croft_random_between(croft_int low, croft_int high, croft_int *out)
{
    unsigned long span;
    unsigned long threshold;
    unsigned long draw;
    unsigned long offset;

    span = (((unsigned long) high - (unsigned long) low) & CROFT_RANDOM_BITS) + 1UL;
    span &= CROFT_RANDOM_BITS;
    draw = croft_random_next();

    if (span == 0) {
        /* Every 32-bit number is allowed, so each draw is used whole. */
        offset = draw;
    } else {
        threshold = ((CROFT_RANDOM_BITS - span) + 1UL) % span;

        while (draw < threshold) {
            draw = croft_random_next();
        }

        offset = draw % span;
    }

    /* low + offset is at most high, but offset alone can be past
       CROFT_INT_MAX when low is negative, so it's added in two steps. */
    if (offset > (unsigned long) CROFT_INT_MAX) {
        *out = (croft_int) (low + CROFT_INT_MAX);
        *out = (croft_int) (*out + (croft_int) (offset - (unsigned long) CROFT_INT_MAX));

        return;
    }

    *out = (croft_int) (low + (croft_int) offset);
}
