/* The Croft runtime: strings, arguments, the console and contract failures. C89. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "croft.h"

static int argument_count = 0;
static char **argument_values = 0;

/* Prints the failure on standard error, apart from what the program
   prints, and stops with exit code 1. What the program printed first is
   flushed first, so the two still come out in order.

   On an 8-bit machine it's printed without the C library's standard
   output, so a program that prints nothing of its own leaves that out.
   z88dk's classic library writes it a character at a time straight to
   its console (fputc_cons), where standard output and standard error go
   too, unbuffered. On a Spectrum whose program never prints, the compiler
   also sends that console through the ROM. On a Commodore the KERNAL's
   CHROUT prints it, as cc65's standard output does, through cc65's
   cbm_k_bsout, which switches a Plus/4's ROM in for the call. A program
   built for no machine in particular (-t none) keeps its strings in
   ASCII, so its letters are turned into PETSCII's, as cc65 turns them in
   a program built for the machine: cc65 starts a program with the
   Commodore's second character set, of small letters and capitals, where
   PETSCII has its small letters at ASCII's capitals and its capitals 128
   further on. Where cc65 turned the strings into PETSCII itself, 'a'
   isn't ASCII's 0x61 either, so they stay as they are. cc65's
   preprocessor reads 'a' in the machine's characters too, so the test is
   made there, where cc65 doesn't warn that it's always true or always
   false. */
void croft_fail(const char *message) CROFT_FAIL_CALL
{
#if defined(__Z88DK) && !defined(__Z88DK_NEWLIB)
    for (; *message != '\0'; message++) {
        fputc_cons(*message);
    }
    fputc_cons('\n');
#elif defined(CROFT_CBM)
    unsigned char code;

    for (; *message != '\0'; message++) {
        code = (unsigned char) *message;
#if 'a' == 0x61
        if (code >= 0x61 && code <= 0x7a) {
            code -= 0x20;
        } else if (code >= 0x41 && code <= 0x5a) {
            code += 0x80;
        }
#endif
        cbm_k_bsout(code);
    }
    cbm_k_bsout(0x0d);
#else
    fflush(stdout);
    fputs(message, stderr);
    fputc('\n', stderr);
#endif
    exit(1);
}

/* Copies size bytes from from to to, which don't overlap. Used for the
   parts of a large value in use, so its unused room is never read. */
void croft_copy(void *to, const void *from, unsigned int size)
{
    unsigned char *bytes = (unsigned char *) to;
    const unsigned char *given = (const unsigned char *) from;
    unsigned int index;
    for (index = 0; index < size; index++) {
        bytes[index] = given[index];
    }
}

void croft_clear_unused(void *items, unsigned int size, unsigned int item_size, croft_length length)
{
    unsigned int used = (unsigned int) length * item_size;
    if (used >= size) {
        return;
    }
    croft_clear((unsigned char *) items + used, size - used);
}

void croft_string_set(const char *text, char *out, croft_length *length, croft_length capacity)
{
    croft_length count = 0;
    while (text[count] != '\0' && count < capacity) {
        out[count] = text[count];
        count++;
    }
    *length = count;
}

croft_string_view croft_string_view_from(const char *text, croft_length length)
{
    croft_string_view view;
    view.text = text;
    view.length = length;
    return view;
}

/* Copies as much of text as fits, forwards, so out may be where text is
   borrowed from. Gives back whether all of it fitted. */
croft_bool croft_string_copy(croft_string_view text, char *out, croft_length *length, croft_length capacity)
{
    croft_length index;
    croft_length count = text.length < capacity ? text.length : capacity;
    for (index = 0; index < count; index++) {
        out[index] = text.text[index];
    }
    *length = count;
    return text.length <= capacity;
}

croft_bool croft_string_equal(croft_string_view a, croft_string_view b)
{
    croft_length index;
    if (a.length != b.length) {
        return 0;
    }
    for (index = 0; index < a.length; index++) {
        if (a.text[index] != b.text[index]) {
            return 0;
        }
    }
    return 1;
}

/* A hash of text's characters, the same for any two equal strings, for a
   large map's or set's hash index: each character is added to the hash so
   far times 33, which an 8-bit machine does with a shift and an add. */
unsigned long croft_string_hash(croft_string_view text)
{
    unsigned long hash = 5381;
    croft_length index;
    for (index = 0; index < text.length; index++) {
        hash = (hash << 5) + hash + (unsigned char) text.text[index];
    }
    return hash;
}

/* Either part may be the characters of out itself, so b is copied first,
   from the end, when a is already in place. */
void croft_string_join(croft_string_view a, croft_string_view b, char *out, croft_length *length, croft_length capacity)
{
    croft_length index;
    CROFT_CHECK(a.length <= capacity && b.length <= capacity - a.length,
                "joined text is longer than a string can hold");
    for (index = b.length; index > 0; index--) {
        out[a.length + index - 1] = b.text[index - 1];
    }
    if (a.text != out) {
        for (index = 0; index < a.length; index++) {
            out[index] = a.text[index];
        }
    }
    *length = (croft_length) (a.length + b.length);
}

/* Adds text to the end of the string at out, which holds *length
   characters and has room for capacity. What doesn't fit is left off, and
   then it gives 0. */
croft_bool croft_string_append(croft_string_view text, char *out, croft_length *length, croft_length capacity)
{
    croft_length added;
    croft_bool fits = croft_string_copy(text, out + *length, &added, (croft_length) (capacity - *length));
    *length = (croft_length) (*length + added);
    return fits;
}

/* Where part first starts in text, at from or later, or -1. The last place
   it can start is the length of text less the length of part, so from is
   never added to, whatever it is. */
croft_int croft_string_find(croft_string_view text, croft_string_view part, croft_int from)
{
    croft_int start;
    croft_int index;
    croft_int last = (croft_int) text.length - (croft_int) part.length;
    for (start = from < 0 ? 0 : from; start <= last; start++) {
        for (index = 0; index < part.length; index++) {
            if (text.text[start + index] != part.text[index]) {
                break;
            }
        }
        if (index == part.length) {
            return start;
        }
    }
    return -1;
}

croft_bool croft_string_starts_with(croft_string_view text, croft_string_view part)
{
    return part.length <= text.length
        && croft_string_equal(croft_string_view_from(text.text, part.length), part);
}

croft_bool croft_string_ends_with(croft_string_view text, croft_string_view part)
{
    return part.length <= text.length
        && croft_string_equal(croft_string_view_from(text.text + text.length - part.length, part.length), part);
}

void croft_string_to_upper(croft_string_view text, char *out, croft_length *length, croft_length capacity)
{
    croft_length index;
    croft_string_copy(text, out, length, capacity);
    for (index = 0; index < *length; index++) {
        if (out[index] >= 'a' && out[index] <= 'z') {
            out[index] = (char) (out[index] - 'a' + 'A');
        }
    }
}

void croft_string_to_lower(croft_string_view text, char *out, croft_length *length, croft_length capacity)
{
    croft_length index;
    croft_string_copy(text, out, length, capacity);
    for (index = 0; index < *length; index++) {
        if (out[index] >= 'A' && out[index] <= 'Z') {
            out[index] = (char) (out[index] - 'A' + 'a');
        }
    }
}

/* Whether a character is a space, a tab, a carriage return or a line feed. */
static croft_bool croft_is_blank(char character)
{
    return character == ' ' || character == '\t' || character == '\r' || character == '\n';
}

/* The text without the spaces, tabs, carriage returns and line feeds at
   either end, still borrowed from text. The view is kept before it is
   returned: zsdcc, z88dk's compiler, fails on returning another function's
   struct straight away. */
croft_string_view croft_string_trimmed(croft_string_view text)
{
    croft_int start = 0;
    croft_int end = text.length;
    croft_string_view trimmed;
    while (start < end && croft_is_blank(text.text[start])) {
        start++;
    }
    while (end > start && croft_is_blank(text.text[end - 1])) {
        end--;
    }
    trimmed = croft_string_part(text, start, end);
    return trimmed;
}

/* The characters from start up to end, still borrowed from text. A start
   past the end is moved back to the end, so the part is empty and points
   at the end of text, never further on: C leaves a pointer further on
   undefined, and on a 16-bit machine it wraps round the address space. */
croft_string_view croft_string_part(croft_string_view text, croft_int start, croft_int end)
{
    croft_string_view part;
    if (start < 0) {
        start = 0;
    }
    if (start > text.length) {
        start = text.length;
    }
    if (end > text.length) {
        end = text.length;
    }
    if (end < start) {
        end = start;
    }
    part.text = text.text + start;
    part.length = (croft_length) (end - start);
    return part;
}

/* Text with each place that holds from changed to to, looking on after each
   one changed. An empty from changes nothing. out is never where text is
   borrowed from. */
void croft_string_replace(croft_string_view text, croft_string_view from, croft_string_view to, char *out,
                          croft_length *length, croft_length capacity)
{
    croft_length at = 0;
    croft_length kept = 0;
    croft_length index;
    croft_string_view part;
    while (at < text.length) {
        part = croft_string_view_from(text.text + at, 1);
        if (from.length > 0 && croft_string_starts_with(croft_string_part(text, at, text.length), from)) {
            part = to;
            at = (croft_length) (at + from.length);
        } else {
            at++;
        }
        CROFT_CHECK(part.length <= capacity - kept, "replaced text is longer than a string can hold");
        for (index = 0; index < part.length; index++) {
            out[kept++] = part.text[index];
        }
    }
    *length = kept;
}

/* Text written count times, one after another. Whether it fits is checked
   first, comparing count with how many times text fits, so a count up to
   the end of croft_int is never multiplied. */
void croft_string_repeat(croft_string_view text, croft_int count, char *out, croft_length *length, croft_length capacity)
{
    croft_length kept = 0;
    croft_length index;
    croft_int round;
    CROFT_CHECK(count <= 0 || text.length == 0 || count <= (croft_int) (capacity / text.length),
                "repeated text is longer than a string can hold");
    for (round = 0; round < count && text.length > 0; round++) {
        for (index = 0; index < text.length; index++) {
            out[kept++] = text.text[index];
        }
    }
    *length = kept;
}

/* Text made width characters long with the characters of fill, over and
   over, before it or after it. Text already that long is kept as it is, and
   an empty fill adds nothing. The length is only taken from a width above
   it, so a width at the bottom of croft_int doesn't go past it. */
void croft_string_pad(croft_string_view text, croft_int width, croft_string_view fill, croft_bool before, char *out,
                      croft_length *length, croft_length capacity)
{
    croft_length missing;
    croft_length added;
    croft_length kept;
    CROFT_CHECK(CROFT_MAX(width, (croft_int) text.length) <= (croft_int) capacity,
                "padded text is longer than a string can hold");
    missing = width > (croft_int) text.length ? (croft_length) (width - (croft_int) text.length) : 0;
    if (fill.length == 0) {
        missing = 0;
    }
    kept = before ? missing : 0;
    croft_string_copy(text, out + kept, length, capacity);
    kept = before ? 0 : text.length;
    for (added = 0; added < missing; added++) {
        out[kept + added] = fill.text[added % fill.length];
    }
    *length = (croft_length) (text.length + missing);
}

/* The line of text that starts at *at, without its "\n" or "\r\n", still
   borrowed from text, and moves *at to the start of the next. */
croft_string_view croft_string_line(croft_string_view text, croft_length *at)
{
    croft_length start = *at;
    croft_length end = start;
    croft_string_view line;
    while (end < text.length && text.text[end] != '\n') {
        end++;
    }
    *at = (croft_length) (end < text.length ? end + 1 : end);
    if (end > start && text.text[end - 1] == '\r') {
        end--;
    }
    line = croft_string_part(text, start, end);
    return line;
}

/* Below zero when a comes before b, byte by byte, the shorter first when one
   starts the other; zero when they are the same, and above zero otherwise. */
int croft_string_compare(croft_string_view a, croft_string_view b)
{
    croft_length index;
    for (index = 0; index < a.length && index < b.length; index++) {
        if (a.text[index] != b.text[index]) {
            return (unsigned char) a.text[index] < (unsigned char) b.text[index] ? -1 : 1;
        }
    }
    return a.length == b.length ? 0 : (a.length < b.length ? -1 : 1);
}

/* The digits of value, with a "-" first when it's below zero. Each digit
   takes one division, and its remainder comes from the low bytes alone,
   since it's only from 0 to 9: a Z80 then calls its 32-bit division once a
   digit rather than twice. */
void croft_int_to_string(croft_int value, char *out, croft_length *length, croft_length capacity)
{
    char digits[10];
    char *at = digits;
    unsigned long remaining = value < 0 ? 0UL - (unsigned long) value : (unsigned long) value;
    unsigned long next;
    croft_length kept = 0;
    do {
        next = remaining / 10;
        *at = (char) ('0' + (unsigned char) ((unsigned char) remaining - (unsigned char) next * 10));
        remaining = next;
        at++;
    } while (remaining > 0);
    if (value < 0 && capacity > 0) {
        out[0] = '-';
        kept = 1;
    }
    while (at != digits && kept < capacity) {
        at--;
        out[kept] = *at;
        kept++;
    }
    *length = kept;
}

/* The digits of value, which is at most 65535, so it fits an unsigned int
   on every machine. Each digit is how many times its power of ten can be
   taken away, so there's no division at all, which a Z80 has to do in a
   library routine. Codegen calls this for a whole number whose Range it
   has checked fits. */
void croft_u16_to_string(unsigned int value, char *out, croft_length *length, croft_length capacity)
{
    static const unsigned int powers[] = {10000U, 1000U, 100U, 10U};
    unsigned char place;
    unsigned int power;
    char digit;
    croft_bool started = 0;
    croft_length kept = 0;
    for (place = 0; place < 4; place++) {
        power = powers[place];
        digit = '0';
        while (value >= power) {
            value -= power;
            digit++;
        }
        if (digit != '0' || started) {
            started = 1;
            if (kept < capacity) {
                out[kept] = digit;
                kept++;
            }
        }
    }
    if (kept < capacity) {
        out[kept] = (char) ('0' + value);
        kept++;
    }
    *length = kept;
}

/* The digits of value, which is from -32767 to 32767, with a "-" first
   when it's below zero. */
void croft_i16_to_string(int value, char *out, croft_length *length, croft_length capacity)
{
    unsigned int magnitude = (unsigned int) value;
    croft_length sign = 0;
    if (value < 0) {
        magnitude = 0U - magnitude;
        if (capacity > 0) {
            out[0] = '-';
            sign = 1;
        }
    }
    croft_u16_to_string(magnitude, out + sign, length, (croft_length) (capacity - sign));
    *length = (croft_length) (*length + sign);
}

/* Adds count characters of text to the end of the string whose characters
   are at out and whose length is at length. Codegen calls this only on a
   string it has made room in for them, so nothing here checks for room. */
void croft_string_add(const char *text, croft_length count, char *out, croft_length *length)
{
    memcpy(out + *length, text, count);
    *length = (croft_length) (*length + count);
}

/* Adds the digits of value, which is at most 65535, so it fits an unsigned
   int on every machine, to the end of the string whose characters are at
   out and whose length is at length. Codegen calls this for a whole number
   whose Range it has checked fits, on a string it has made room in for the
   most digits that Range can have, so nothing here checks for room.

   Each digit is how many times its power of ten can be taken away, so
   there's no division at all, which a Z80 has to do in a library routine.
   Each power is written out, so it's compared and taken away as a constant,
   and the last two digits are worked out in an unsigned char. */
void croft_u16_append(unsigned int value, char *out, croft_length *length)
{
    char *at = out + *length;
    char *first = at;
    unsigned char small;
    char digit = '0';
    while (value >= 10000U) {
        value -= 10000U;
        digit++;
    }
    if (digit != '0') {
        *at++ = digit;
    }
    digit = '0';
    while (value >= 1000U) {
        value -= 1000U;
        digit++;
    }
    if (digit != '0' || at != first) {
        *at++ = digit;
    }
    digit = '0';
    while (value >= 100U) {
        value -= 100U;
        digit++;
    }
    if (digit != '0' || at != first) {
        *at++ = digit;
    }
    small = (unsigned char) value;
    digit = '0';
    while (small >= 10) {
        small -= 10;
        digit++;
    }
    if (digit != '0' || at != first) {
        *at++ = digit;
    }
    *at++ = (char) ('0' + small);
    *length = (croft_length) (at - out);
}

/* Adds the digits of value, which is from -32767 to 32767, with a "-"
   first when it's below zero, as croft_u16_append adds them. */
void croft_i16_append(int value, char *out, croft_length *length)
{
    unsigned int magnitude = (unsigned int) value;
    if (value < 0) {
        magnitude = 0U - magnitude;
        out[*length] = '-';
        *length = (croft_length) (*length + 1);
    }
    croft_u16_append(magnitude, out, length);
}

/* The one character whose code is code. A code that isn't from 0 to 255
   stops the program. */
void croft_string_from_code(croft_int code, char *out, croft_length *length, croft_length capacity)
{
    CROFT_CHECK(code >= 0 && code <= 255, "a character code is from 0 to 255");
    *length = 0;
    if (capacity > 0) {
        out[0] = (char) (unsigned char) ((unsigned long) code & 0xFFUL);
        *length = 1;
    }
}

/* The 32 bits of value in hexadecimal, in capitals with no leading zeros,
   so a number below zero gives its two's complement: -1 is FFFFFFFF. */
void croft_int_to_hex(croft_int value, char *out, croft_length *length, croft_length capacity)
{
    char digits[8];
    int count = 0;
    unsigned long remaining = (unsigned long) value & 0xFFFFFFFFUL;
    do {
        digits[count] = "0123456789ABCDEF"[remaining % 16];
        remaining /= 16;
        count++;
    } while (remaining > 0);
    *length = 0;
    while (count > 0 && *length < capacity) {
        count--;
        out[*length] = digits[count];
        (*length)++;
    }
}

/* The value of one hexadecimal digit, in either case, or -1 for any other
   character. */
static int croft_hex_digit(char character)
{
    if (character >= '0' && character <= '9') {
        return character - '0';
    }
    if (character >= 'A' && character <= 'F') {
        return character - 'A' + 10;
    }
    if (character >= 'a' && character <= 'f') {
        return character - 'a' + 10;
    }
    return -1;
}

/* A hash of a number's bytes, the same for any two equal numbers: 0 and
   -0 are equal but differ in their bytes, so every zero hashes to 0. */
unsigned long croft_float_hash(double value)
{
    const unsigned char *bytes = (const unsigned char *) &value;
    unsigned long hash = 5381;
    unsigned int index;
    if (value == 0) {
        return 0;
    }
    for (index = 0; index < sizeof (value); index++) {
        hash = (hash << 5) + hash + bytes[index];
    }
    return hash;
}

/* A Float as text with six significant digits, as printf's %g writes it:
   2.5, -0.125 or 1.23457e+06. Characters past capacity are left out. */
void croft_float_to_string(double value, char *out, croft_length *length, croft_length capacity)
{
    char digits[32];
    croft_length count;
    sprintf(digits, "%g", value);
    count = 0;
    while (digits[count] != '\0' && count < capacity) {
        out[count] = digits[count];
        count++;
    }
    *length = count;
}

/* A number with places digits after its point, rounded as C's printf rounds
   it: -0.1690751638 with 9 places is "-0.169075164". Places are from 0 to
   17. The buffer holds the longest such text a double can give: a sign,
   the 309 digits before the point of the largest, the point and 17 places. */
void croft_float_to_fixed(double value, int places, char *out, croft_length *length, croft_length capacity)
{
    char digits[330];
    croft_length count;
    if (places < 0) {
        places = 0;
    }
    if (places > 17) {
        places = 17;
    }
    sprintf(digits, "%.*f", places, value);
    count = 0;
    while (digits[count] != '\0' && count < capacity) {
        out[count] = digits[count];
        count++;
    }
    *length = count;
}

/* A whole number's digits in base 2, 16 or 10, with a '-' in front below
   zero: -255 in base 16 is "-ff", or "-FF" when upper. */
void croft_int_to_digits(croft_int value, int base, croft_bool upper, char *out, croft_length *length, croft_length capacity)
{
    char digits[32];
    const char *letters = upper ? "0123456789ABCDEF" : "0123456789abcdef";
    int count = 0;
    croft_bool negative = value < 0;
    unsigned long remaining = negative ? 0UL - (unsigned long) value : (unsigned long) value;
    unsigned long radix = (base == 2 || base == 16) ? (unsigned long) base : 10UL;
    remaining &= 0xFFFFFFFFUL;
    do {
        digits[count] = letters[remaining % radix];
        remaining /= radix;
        count++;
    } while (remaining > 0 && count < 32);
    *length = 0;
    if (negative && capacity > 0) {
        out[*length] = '-';
        (*length)++;
    }
    while (count > 0 && *length < capacity) {
        count--;
        out[*length] = digits[count];
        (*length)++;
    }
}

/* Adds one character to the text being padded, when there's room. */
static void croft_pad_put(char character, char *out, croft_length *length, croft_length capacity)
{
    if (*length < capacity) {
        out[*length] = character;
        (*length)++;
    }
}

/* The first cut characters of text, padded with fill up to width characters:
   at the end for align '<', at the start for '>', on both sides for '^',
   with any odd one at the end, and for '=' between a number's sign and its
   digits, so -5 padded with '0' to 5 is "-0005". A number that isn't
   digits, "inf" or "nan", is padded with spaces at the start instead, as
   C's printf does. With plus, a number that doesn't start with
   '-' gets a '+'. */
void croft_format_pad(croft_string_view text, croft_u16 cut, croft_bool plus, char fill, char align, croft_u16 width, char *out, croft_length *length, croft_length capacity)
{
    unsigned long size;
    unsigned long room;
    unsigned long before;
    unsigned long index;
    croft_length start = 0;
    croft_bool sign;
    if (text.length > cut) {
        text.length = cut;
    }
    sign = plus && (text.length == 0 || text.text[0] != '-');
    size = (unsigned long) text.length + (sign ? 1UL : 0UL);
    room = width > size ? width - size : 0;
    if (align == '=') {
        start = (croft_length) (text.length > 0 && text.text[0] == '-' ? 1 : 0);
        if (start >= text.length || text.text[start] == 'i' || text.text[start] == 'n') {
            align = '>';
            fill = ' ';
        }
    }
    before = align == '<' ? 0 : align == '^' ? room / 2 : room;
    *length = 0;
    if (align == '=') {
        before = 0;
        if (sign) {
            croft_pad_put('+', out, length, capacity);
        }
        if (start == 1) {
            croft_pad_put('-', out, length, capacity);
        }
        for (index = 0; index < room; index++) {
            croft_pad_put(fill, out, length, capacity);
        }
        room = 0;
    }
    for (index = 0; index < before; index++) {
        croft_pad_put(fill, out, length, capacity);
    }
    if (sign && align != '=') {
        croft_pad_put('+', out, length, capacity);
    }
    for (index = start; index < (unsigned long) text.length; index++) {
        croft_pad_put(text.text[index], out, length, capacity);
    }
    for (index = before; index < room; index++) {
        croft_pad_put(fill, out, length, capacity);
    }
}

/* A whole number written in hexadecimal, with no prefix or sign, read as
   the 32 bits of an Int, so FFFFFFFF is -1. Text that isn't one, or needs
   more than 32 bits, gives 0. */
croft_bool croft_string_from_hex(croft_string_view text, croft_int *out)
{
    unsigned long value = 0;
    int digit;
    croft_length index;
    if (text.length == 0) {
        return 0;
    }
    for (index = 0; index < text.length; index++) {
        digit = croft_hex_digit(text.text[index]);
        if (digit < 0 || value > 0x0FFFFFFFUL) {
            return 0;
        }
        value = value * 16 + (unsigned long) digit;
    }
    *out = croft_int_from_bits(value);
    return 1;
}

croft_bool croft_string_to_int(croft_string_view text, croft_int *out)
{
    unsigned long value = 0;
    unsigned long limit;
    unsigned long digit;
    croft_length index = 0;
    croft_bool negative = text.length > 0 && text.text[0] == '-';
    if (negative) {
        index = 1;
    }
    if (index == text.length) {
        return 0;
    }

    /* Int holds -2147483648 to 2147483647 on every target, so the number
       is read as an unsigned long, which has at least 32 bits, and refused
       as soon as it goes past what Int can hold. */
    limit = negative ? 2147483648UL : 2147483647UL;
    for (; index < text.length; index++) {
        if (text.text[index] < '0' || text.text[index] > '9') {
            return 0;
        }
        digit = (unsigned long) (text.text[index] - '0');
        if (value > (limit - digit) / 10) {
            return 0;
        }
        value = value * 10 + digit;
    }

    if (negative && value > 0) {
        *out = -(croft_int) (value - 1) - 1;
        return 1;
    }
    *out = (croft_int) value;
    return 1;
}

void croft_arguments_set(int count, char **values)
{
    argument_count = count;
    argument_values = values;
}

croft_int croft_argument_count(void)
{
    return argument_count > 0 ? argument_count - 1 : 0;
}

/* One command-line argument. One longer than the string stops the
   program, rather than being cut short. */
void croft_argument(croft_int index, char *out, croft_length *length, croft_length capacity)
{
    const char *text = argument_values[index + 1];
    croft_string_set(text, out, length, capacity);
    CROFT_CHECK(text[*length] == '\0', "an argument is longer than a string can hold");
}

/* Prints the text and ends the line. Output to a terminal goes out a line
   at a time and output to a file or a pipe goes out in blocks, as C's
   standard output does: it's flushed before a line is read, before a
   failed check stops the program, before the program waits on a socket or
   the clock, and when it ends. z88dk writes a character at a time, since
   some machines' C libraries, such as z88dk's for its test machine, write
   nothing to the screen through fwrite. */
void croft_console_print(croft_string_view text, croft_unit *out)
{
#ifdef __Z88DK
    croft_length index;
    for (index = 0; index < text.length; index++) {
        putchar(text.text[index]);
    }
#else
    fwrite(text.text, 1, text.length, stdout);
#endif
    putchar('\n');
    *out = 0;
}

/* Writes the text without starting a line, to the same output as
   croft_console_print, so the two keep their order. It's flushed as
   croft_console_print's lines are, so writing a little at a time costs no
   more than writing it at once. z88dk writes it a character at a time, as
   croft_console_print does. */
void croft_console_write(croft_string_view text, croft_unit *out)
{
#ifdef __Z88DK
    croft_length index;
    for (index = 0; index < text.length; index++) {
        putchar(text.text[index]);
    }
#else
    fwrite(text.text, 1, text.length, stdout);
#endif
    *out = 0;
}

/* Writes the bytes as they are, NUL bytes included, to the same output as
   croft_console_print, without flushing it, as croft_console_write does.
   On z88dk each byte goes out as the character with that code, a
   character at a time. */
void croft_console_write_bytes(croft_bytes_view bytes, croft_unit *out)
{
#ifdef __Z88DK
    croft_length index;
    for (index = 0; index < bytes.length; index++) {
        putchar(bytes.items[index]);
    }
#else
    fwrite(bytes.items, 1, bytes.length, stdout);
#endif
    *out = 0;
}

/* Prints a line on the error output, apart from what croft_console_print
   writes. */
void croft_console_print_error(croft_string_view text, croft_unit *out)
{
    fwrite(text.text, 1, text.length, stderr);
    fputc('\n', stderr);
    *out = 0;
}

/* The next line of input, without its "\n" or "\r\n". At the end of the
   input, with nothing read, *present is 0. A line longer than the string
   stops the program rather than being cut short. */
void croft_console_read_line(croft_bool *present, char *out, croft_length *length, croft_length capacity)
{
#ifndef __Z88DK
    /* A part of the line at a time, through fgets, which takes the stream's
       lock once rather than once a character as getchar does. */
    char part[256];
    size_t end;
    size_t room;
    croft_bool read = 0;
    croft_bool full = 0;
    croft_bool more = 1;
    croft_bool newline;
    croft_bool held = 0;

    /* What Console.write wrote, such as a question, goes out before the
       answer is read. */
    fflush(stdout);
    *length = 0;
    while (more) {
        /* fgets leaves the bytes past the zero it ends with alone, so the
           "\n"s set here show which zero is its end when the line holds a
           zero byte of its own. */
        memset(part, '\n', sizeof (part));
        if (fgets(part, (int) sizeof (part), stdin) == NULL) {
            break;
        }
        read = 1;
        end = strlen(part);
        while (end + 1 < sizeof (part) && !(part[end + 1] == '\n' && (end + 2 == sizeof (part) || part[end + 2] == '\n'))) {
            end += 1 + strlen(part + end + 1);
        }
        newline = end > 0 && part[end - 1] == '\n';
        more = !newline && end + 1 == sizeof (part);
        if (newline) {
            end--;
        }

        /* A "\r" that ended the last part is kept unless this part is the
           "\n" after it. */
        if (held && !(newline && end == 0)) {
            if (*length == capacity) {
                full = 1;
            } else {
                out[*length] = '\r';
                (*length)++;
            }
        }
        held = 0;
        if (end > 0 && part[end - 1] == '\r' && (newline || more)) {
            held = more;
            end--;
        }

        room = (size_t) (capacity - *length);
        if (end > room) {
            full = 1;
            end = room;
        }
        memcpy(out + *length, part, end);
        *length += (croft_length) end;
    }

    /* A "\r" just before the end of the input is part of the line. */
    if (held) {
        if (*length == capacity) {
            full = 1;
        } else {
            out[*length] = '\r';
            (*length)++;
        }
    }
#else
    int character;
    int next;
    croft_bool read = 0;
    croft_bool full = 0;

    *length = 0;
    for (;;) {
        character = getchar();
        if (character == EOF) {
            break;
        }
        read = 1;
        if (character == '\n') {
            break;
        }
        if (character == '\r') {
            next = getchar();
            if (next == '\n') {
                break;
            }
            if (next != EOF) {
                ungetc(next, stdin);
            }
        }
        if (*length == capacity) {
            full = 1;
            continue;
        }
        out[*length] = (char) character;
        (*length)++;
    }
#endif

    CROFT_CHECK(!full, "a line is longer than a string can hold");
    *present = read;
}

/* The longest environment variable name getenv is given. */
#define CROFT_ENVIRONMENT_NAME_CAPACITY 127

/* The value of an environment variable, or *present 0 when it isn't set. A
   name no variable can have, being empty, longer than
   CROFT_ENVIRONMENT_NAME_CAPACITY, or holding '=' or a NUL byte, is never
   set, so it is never cut short into the name of another variable. A
   value longer than the string stops the program rather than being cut
   short. z88dk's C library has no getenv, so its machines have no
   variables set. */
void croft_environment_get(croft_string_view name, croft_bool *present, char *out, croft_length *length,
                           croft_length capacity)
{
    char key[CROFT_ENVIRONMENT_NAME_CAPACITY + 1];
    const char *value;
    croft_length index;

    *present = 0;
    *length = 0;
    if (name.length == 0 || name.length > CROFT_ENVIRONMENT_NAME_CAPACITY) {
        return;
    }
    for (index = 0; index < name.length; index++) {
        if (name.text[index] == '\0' || name.text[index] == '=') {
            return;
        }
        key[index] = name.text[index];
    }
    key[name.length] = '\0';

#ifdef __Z88DK
    value = NULL;
#else
    value = getenv(key);
#endif
    if (value == NULL) {
        return;
    }

    croft_string_set(value, out, length, capacity);
    CROFT_CHECK(value[*length] == '\0', "an environment value is longer than a string can hold");
    *present = 1;
}

/* Stops the program with an exit code, which the call has checked against
   its Range(0, 255). */
void croft_process_exit(croft_int code, croft_unit *out)
{
    *out = 0;
    exit((int) (code & 255));
}
