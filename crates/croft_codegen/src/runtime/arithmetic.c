/* Whole numbers: exactly 32 bits on every machine. Arithmetic past them
   stops the program when checks are on, and wraps around in 32 bits when
   they are off; dividing by zero stops it, or gives 0. The work is done in
   unsigned numbers, where C says what happens past the end, and never in
   signed ones, where it does not. These functions are written into the
   program's own C file, not the runtime's, so the C compiler can inline
   them where they're called, as in a loop that adds up. */

/* The number whose 32 bits are the low 32 bits of bits, without relying on
   the compiler to wrap a number too big for a croft_int. */
croft_int croft_int_from_bits(unsigned long bits)
{
    bits &= 0xFFFFFFFFUL;
    return bits > 0x7FFFFFFFUL ? -(croft_int) (0xFFFFFFFFUL - bits) - 1 : (croft_int) bits;
}

/* How far a number is from zero, which for the lowest is 2147483648. */
unsigned long croft_int_magnitude(croft_int value)
{
    return value < 0 ? 0UL - (unsigned long) value : (unsigned long) value;
}

/* a + b, saying message when it doesn't fit. */
static croft_int croft_add_checking(croft_int a, croft_int b, const char *message)
{
    CROFT_CHECK(b < 0 ? a >= CROFT_INT_MIN - b : a <= CROFT_INT_MAX - b, message);
    (void) message;
    return croft_int_from_bits((unsigned long) a + (unsigned long) b);
}

/* a - b, saying message when it doesn't fit. */
static croft_int croft_subtract_checking(croft_int a, croft_int b, const char *message)
{
    CROFT_CHECK(b < 0 ? a <= CROFT_INT_MAX + b : a >= CROFT_INT_MIN + b, message);
    (void) message;
    return croft_int_from_bits((unsigned long) a - (unsigned long) b);
}

/* Whether a * b fits in 32 bits. */
croft_bool croft_int_multiply_fits(croft_int a, croft_int b)
{
    unsigned long left = croft_int_magnitude(a);
    unsigned long right = croft_int_magnitude(b);
    unsigned long most = (a < 0) != (b < 0) ? 0x80000000UL : 0x7FFFFFFFUL;
    return right == 0 || left <= most / right;
}

/* a * b, saying message when it doesn't fit. The product's low 32 bits are
   the same however wide unsigned long is. */
static croft_int croft_multiply_checking(croft_int a, croft_int b, const char *message)
{
    CROFT_CHECK(croft_int_multiply_fits(a, b), message);
    (void) message;
    return croft_int_from_bits((unsigned long) a * (unsigned long) b);
}

/* -a, saying message for the lowest number, whose negative needs 33 bits. */
static croft_int croft_negate_checking(croft_int a, const char *message)
{
    CROFT_CHECK(a != CROFT_INT_MIN, message);
    (void) message;
    return croft_int_from_bits(0UL - (unsigned long) a);
}

/* How far a is from zero, saying message for the lowest number. */
static croft_int croft_abs_checking(croft_int a, const char *message)
{
    CROFT_CHECK(a != CROFT_INT_MIN, message);
    (void) message;
    return croft_int_from_bits(croft_int_magnitude(a));
}

croft_int croft_int_add(croft_int a, croft_int b)
{
    return croft_add_checking(a, b, CROFT_WHOLE_TOO_BIG);
}

croft_int croft_int_subtract(croft_int a, croft_int b)
{
    return croft_subtract_checking(a, b, CROFT_WHOLE_TOO_BIG);
}

croft_int croft_int_multiply(croft_int a, croft_int b)
{
    return croft_multiply_checking(a, b, CROFT_WHOLE_TOO_BIG);
}

/* Rounds toward zero, which C89 leaves up to the compiler for a number
   below zero. The lowest number divided by -1 is one past the highest. */
croft_int croft_int_divide(croft_int a, croft_int b)
{
    unsigned long quotient;
    CROFT_CHECK(b != 0, "division by zero");
    CROFT_CHECK(a != CROFT_INT_MIN || b != -1, CROFT_WHOLE_TOO_BIG);
    if (b == 0) {
        return 0;
    }
    quotient = croft_int_magnitude(a) / croft_int_magnitude(b);
    return croft_int_from_bits((a < 0) != (b < 0) ? 0UL - quotient : quotient);
}

/* Has the sign of a, as the quotient rounds toward zero. */
croft_int croft_int_remainder(croft_int a, croft_int b)
{
    unsigned long remainder;
    CROFT_CHECK(b != 0, "division by zero");
    if (b == 0) {
        return 0;
    }
    remainder = croft_int_magnitude(a) % croft_int_magnitude(b);
    return croft_int_from_bits(a < 0 ? 0UL - remainder : remainder);
}

croft_int croft_int_negate(croft_int a)
{
    return croft_negate_checking(a, CROFT_WHOLE_TOO_BIG);
}

croft_int croft_int_abs(croft_int a)
{
    return croft_abs_checking(a, CROFT_WHOLE_TOO_BIG);
}

/* The base multiplied by itself exponent times, through croft_int_multiply,
   so a power past 32 bits stops the program or wraps around as `*` does.
   An exponent below zero stops it, or gives 0. The base is only squared
   when more of the exponent needs it, so a power that fits never stops. */
croft_int croft_int_pow(croft_int base, croft_int exponent)
{
    croft_int power = 1;
    CROFT_CHECK(exponent >= 0, "pow's exponent is below zero");
    if (exponent < 0) {
        return 0;
    }
    while (exponent > 0) {
        if (exponent % 2 == 1) {
            power = croft_int_multiply(power, base);
        }
        exponent /= 2;
        if (exponent > 0) {
            base = croft_int_multiply(base, base);
        }
    }
    return power;
}

/* The number kept from low to high. A low above the high stops the
   program, or gives the low. Decimals with the same places compare as
   their whole numbers of smallest units, so they are clamped here too. */
croft_int croft_int_clamp(croft_int number, croft_int low, croft_int high)
{
    CROFT_CHECK(low <= high, "clamp's low is above its high");
    if (number > high) {
        number = high;
    }
    return number < low ? low : number;
}

/* croft_int_clamp for a Float. */
double croft_float_clamp(double number, double low, double high)
{
    CROFT_CHECK(low <= high, "clamp's low is above its high");
    if (number > high) {
        number = high;
    }
    return number < low ? low : number;
}

/* The square root of a Float, from the C library's sqrt in <math.h>, which
   program.c includes when it keeps this function. A number below zero
   stops the program when checks are on; with them off, sqrt gives what it
   gives there, which isn't a number. A value that's already not a number
   goes through as it is. */
double croft_float_sqrt(double number)
{
    CROFT_CHECK(!(number < 0.0), "sqrt's number is below zero");
    return sqrt(number);
}

/* The whole number a Float rounds to, or its floor, when that fits in 32
   bits. One that doesn't, or a Float that isn't a number, stops the program
   with checks on. C leaves converting such a Float to a whole number
   undefined, so with checks off it gives the nearest of the lowest and
   highest whole numbers instead, and 0 for one that isn't a number. Both
   work from the Float cut toward zero, which C defines for every Float
   whose whole part fits, so neither needs the C maths library. */
static croft_int croft_float_out_of_range(double number)
{
    CROFT_CHECK(0, CROFT_WHOLE_TOO_BIG);
    if (number > 0) {
        return CROFT_INT_MAX;
    }
    return number < 0 ? CROFT_INT_MIN : 0;
}

/* A Float from -2147483648 to below 2147483648 cut toward zero. One below
   -1073741824 is moved up by that much first and back down after, since
   zsdcc converts -2147483648 to a whole number wrongly. */
static croft_int croft_float_cut(double number)
{
    if (number < -1073741824.0) {
        return (croft_int) (number + 1073741824.0) - (croft_int) 1073741824L;
    }
    return (croft_int) number;
}

/* The nearest whole number, with a half going to the even one, as a
   Decimal's round does: 2.5 gives 2 and -1.5 gives -2. */
croft_int croft_float_round(double number)
{
    croft_int whole;
    double part;
    if (!(number >= -2147483648.5 && number < 2147483647.5)) {
        return croft_float_out_of_range(number);
    }
    whole = croft_float_cut(number);
    part = number - (double) whole;
    if (part > 0.5 || (part == 0.5 && whole % 2 != 0)) {
        return whole + 1;
    }
    if (part < -0.5 || (part == -0.5 && whole % 2 != 0)) {
        return whole - 1;
    }
    return whole;
}

/* The largest whole number that isn't above the Float: -2.5 gives -3. */
croft_int croft_float_floor(double number)
{
    croft_int whole;
    if (!(number >= -2147483648.0 && number < 2147483648.0)) {
        return croft_float_out_of_range(number);
    }
    whole = croft_float_cut(number);
    return (double) whole > number ? whole - 1 : whole;
}

/* The checked arithmetic of Std.Numbers: whether the answer fits in 32
   bits, with the answer written to out when it does and 0 when it doesn't.
   Whatever the checks, these never stop the program. */
croft_bool croft_int_checked_add(croft_int a, croft_int b, croft_int *out)
{
    croft_bool fits = b < 0 ? a >= CROFT_INT_MIN - b : a <= CROFT_INT_MAX - b;
    *out = fits ? croft_int_from_bits((unsigned long) a + (unsigned long) b) : 0;
    return fits;
}

croft_bool croft_int_checked_subtract(croft_int a, croft_int b, croft_int *out)
{
    croft_bool fits = b < 0 ? a <= CROFT_INT_MAX + b : a >= CROFT_INT_MIN + b;
    *out = fits ? croft_int_from_bits((unsigned long) a - (unsigned long) b) : 0;
    return fits;
}

croft_bool croft_int_checked_multiply(croft_int a, croft_int b, croft_int *out)
{
    croft_bool fits = croft_int_multiply_fits(a, b);
    *out = fits ? croft_int_from_bits((unsigned long) a * (unsigned long) b) : 0;
    return fits;
}

/* Through unsigned long, since C leaves shifting a negative number left
   undefined; the bits shifted past the 32 are lost. */
croft_int croft_int_shift_left(croft_int value, croft_int amount)
{
    return croft_int_from_bits((unsigned long) value << amount);
}

/* The smallest units of decimals are whole numbers too, but say so when
   they don't fit. */
croft_int croft_decimal_add(croft_int a, croft_int b)
{
    return croft_add_checking(a, b, CROFT_DECIMAL_TOO_BIG);
}

croft_int croft_decimal_subtract(croft_int a, croft_int b)
{
    return croft_subtract_checking(a, b, CROFT_DECIMAL_TOO_BIG);
}

/* A decimal times a whole number, or a whole number made a decimal by
   multiplying it by the units in one. */
croft_int croft_decimal_scale(croft_int a, croft_int b)
{
    return croft_multiply_checking(a, b, CROFT_DECIMAL_TOO_BIG);
}

croft_int croft_decimal_negate(croft_int a)
{
    return croft_negate_checking(a, CROFT_DECIMAL_TOO_BIG);
}

/* Multiplying and dividing decimals, rounded half to even. They're here
   with the rest of the arithmetic, in the program's own C file, since a
   loop that works out prices multiplies on every turn. */

/* value, a magnitude, with the sign given, when it fits in 32 bits and over
   is not set; otherwise its low 32 bits, once the check has stopped a
   checked program. */
static croft_int croft_decimal_with_sign(unsigned long value, croft_bool negative, croft_bool over)
{
    CROFT_CHECK(!over && value <= (negative ? 0x80000000UL : 0x7FFFFFFFUL), CROFT_DECIMAL_TOO_BIG);
    return croft_int_from_bits(negative ? 0UL - value : value);
}

/* n / d rounded half to even. Compares r with d - r, so r * 2 can't overflow. */
static unsigned long croft_divide_magnitude_even(unsigned long n, unsigned long d)
{
    unsigned long quotient = n / d;
    unsigned long remainder = n % d;
    if (remainder > d - remainder || (remainder == d - remainder && (quotient & 1UL))) {
        quotient++;
    }
    return quotient;
}

/* x * y / d rounded half to even, for magnitudes below 2 to the 32 and a d
   from 1 to 2 to the 31. *over is set when the answer needs more than 32
   bits, and its low 32 bits are given back. With a CROFT_WIDE type the
   product fits in it, so the machine's own multiply and divide do the work.
   Without one, as on 8-bit machines, no step needs more than 32 bits: the
   product is made as eight bytes, then divided a bit at a time. Both give
   the same answer. */
static unsigned long croft_multiply_divide(unsigned long x, unsigned long y, unsigned long d, croft_bool *over)
{
#ifdef CROFT_WIDE
    CROFT_WIDE product = (CROFT_WIDE) x * y;
    CROFT_WIDE quotient = product / d;
    CROFT_WIDE remainder = product % d;
    if (remainder > d - remainder || (remainder == d - remainder && (quotient & 1U))) {
        quotient++;
    }
    *over = quotient > 0xFFFFFFFFUL;
    return (unsigned long) (quotient & 0xFFFFFFFFUL);
#else
    unsigned char product[8];
    unsigned long carry;
    unsigned long remainder = 0;
    unsigned long quotient = 0;
    int row;
    int column;
    int bit;
    *over = 0;
    for (row = 0; row < 8; row++) {
        product[row] = 0;
    }
    for (row = 0; row < 4; row++) {
        carry = 0;
        for (column = 0; column < 4; column++) {
            carry += product[row + column] + ((x >> (8 * row)) & 0xFFUL) * ((y >> (8 * column)) & 0xFFUL);
            product[row + column] = (unsigned char) (carry & 0xFFUL);
            carry >>= 8;
        }
        product[row + 4] = (unsigned char) carry;
    }
    for (bit = 63; bit >= 0; bit--) {
        remainder = (remainder << 1) | ((product[bit / 8] >> (bit % 8)) & 1U);
        if (quotient & 0x80000000UL) {
            *over = 1;
        }
        quotient = (quotient << 1) & 0xFFFFFFFFUL;
        if (remainder >= d) {
            remainder -= d;
            quotient |= 1UL;
        }
    }
    if (remainder > d - remainder || (remainder == d - remainder && (quotient & 1UL))) {
        if (quotient == 0xFFFFFFFFUL) {
            *over = 1;
        }
        quotient = (quotient + 1UL) & 0xFFFFFFFFUL;
    }
    return quotient;
#endif
}

croft_int croft_divide_even(croft_int numerator, croft_int denominator)
{
    CROFT_CHECK(denominator != 0, "division by zero");
    if (denominator == 0) {
        return 0;
    }
    return croft_decimal_with_sign(
        croft_divide_magnitude_even(croft_int_magnitude(numerator), croft_int_magnitude(denominator)),
        (numerator < 0) != (denominator < 0), 0);
}

/* a * b / scale. */
croft_int croft_decimal_multiply(croft_int a, croft_int b, croft_int scale)
{
    croft_bool over;
    unsigned long product =
        croft_multiply_divide(croft_int_magnitude(a), croft_int_magnitude(b), (unsigned long) scale, &over);
    return croft_decimal_with_sign(product, (a < 0) != (b < 0), over);
}

/* a * scale / b. */
croft_int croft_decimal_divide(croft_int a, croft_int b, croft_int scale)
{
    croft_bool over;
    unsigned long quotient;
    CROFT_CHECK(b != 0, "division by zero");
    if (b == 0) {
        return 0;
    }
    quotient = croft_multiply_divide(croft_int_magnitude(a), (unsigned long) scale, croft_int_magnitude(b), &over);
    return croft_decimal_with_sign(quotient, (a < 0) != (b < 0), over);
}
