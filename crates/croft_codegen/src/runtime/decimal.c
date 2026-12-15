
/* Decimals: whole numbers of hundredths for Decimal<2>, kept in the 32 bits
   of a croft_int. Their arithmetic is in arithmetic.c, which is written into
   the program's own C file; turning them into text and back stays here. */

/* A decimal written with an optional "-", digits, and optionally a point
   and up to places more digits, as a whole number of its smallest units.
   Text that isn't one, has more places, or doesn't fit in 32 bits gives 0. */
croft_bool croft_string_to_decimal(croft_string_view text, croft_int places, croft_int *out)
{
    unsigned long value = 0;
    unsigned long limit;
    unsigned long digit;
    croft_int given = 0;
    croft_length index = 0;
    croft_length whole = 0;
    croft_bool point = 0;
    croft_bool negative = text.length > 0 && text.text[0] == '-';
    if (negative) {
        index = 1;
    }

    /* As croft_string_to_int does, the units are read as an unsigned long
       and refused as soon as they go past what 32 bits hold. */
    limit = negative ? 2147483648UL : 2147483647UL;
    for (; index < text.length; index++) {
        if (text.text[index] == '.' && !point) {
            point = 1;
            continue;
        }
        if (text.text[index] < '0' || text.text[index] > '9') {
            return 0;
        }
        if (point) {
            given++;
        } else {
            whole++;
        }
        if (given > places) {
            return 0;
        }
        digit = (unsigned long) (text.text[index] - '0');
        if (value > (limit - digit) / 10) {
            return 0;
        }
        value = value * 10 + digit;
    }
    if (whole == 0 || (point && given == 0)) {
        return 0;
    }
    for (; given < places; given++) {
        if (value > limit / 10) {
            return 0;
        }
        value *= 10;
    }

    if (negative && value > 0) {
        *out = -(croft_int) (value - 1) - 1;
        return 1;
    }
    *out = (croft_int) value;
    return 1;
}

void croft_decimal_to_string(croft_int value, croft_int places, char *out, croft_length *length, croft_length capacity)
{
    unsigned long scale = 1;
    unsigned long remaining;
    croft_int place;
    for (place = 0; place < places; place++) {
        scale *= 10;
    }
    remaining = croft_int_magnitude(value);
    croft_int_to_string((croft_int) (remaining / scale), out, length, capacity);
    if (value < 0 && *length < capacity - 1) {
        for (place = *length; place > 0; place--) {
            out[place] = out[place - 1];
        }
        out[0] = '-';
        (*length)++;
    }
    if (*length < capacity) {
        out[*length] = '.';
        (*length)++;
    }
    remaining %= scale;
    while (scale > 1 && *length < capacity) {
        scale /= 10;
        out[*length] = (char) ('0' + remaining / scale);
        (*length)++;
        remaining %= scale;
    }
}
