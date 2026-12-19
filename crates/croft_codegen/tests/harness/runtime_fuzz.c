/* Calls the runtime's string, bytes and number functions with random
   values, many of them at and around the ends of what each one takes, and
   checks that each keeps to the room it's given and the answers agree.
   Built with AddressSanitizer, every value read and every room written to
   is allocated at exactly its size, so a read or write one past its end
   stops the program with a report.

   The first argument is the seed and the second how many cases to try, so
   a failure repeats. A broken check comes back here through longjmp instead
   of stopping the program, so one run goes through every case, and the
   harness checks that the arithmetic stops exactly when the checked
   arithmetic of Std.Numbers says the answer doesn't fit. */
#include <math.h>
#include <setjmp.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Where croft_fail goes back to, in place of stopping the program. */
static jmp_buf stopped;

#define exit(code) ((void) (code), longjmp(stopped, 1))
#include "croft.h"
#include "croft_runtime.c"
#include "arithmetic.c"
#include "clear.c"
#include "reading.c"
#include "decimal.c"
#include "bytes.c"
#include "saving.c"
#include "encoding.c"
#undef exit

/* Whether lengths have 32 bits in this build, as on a target whose
   max_length is past 65535. */
#define LONG_LENGTHS (sizeof (croft_length) > 2)

/* The most a length in a case is: 65535, the most 16 bits count, or where
   lengths have 32 bits, well past that but small enough to allocate. A
   length near a room less a longer length is cut to this too. */
#define MOST (LONG_LENGTHS ? 300000UL : 65535UL)

/* The most a save writes for a length: two bytes, whatever the target. */
#define MOST_SAVED 65535UL

/* Room sizes worth trying: none, a little, the default sizes of a string
   and of Bytes and either side of them, and the largest 16 bits count. */
static const unsigned long rooms[] = {0, 1, 2, 3, 4, 5, 7, 8, 31, 32, 33, 63, 64, 65, 255, 256, 1000, 65534, 65535};

/* Room sizes past 16 bits, tried too when lengths have 32. */
static const unsigned long long_rooms[] = {65536, 65537, 70000, 131072};

/* Numbers worth trying: the ends of 32 bits and either side of them, and
   the places where 16 bits end. */
static const croft_int numbers[] = {
    CROFT_INT_MIN, CROFT_INT_MIN + 1, -65536L, -65535L, -32768L, -256, -2, -1, 0, 1, 2, 10, 255, 256,
    32767L, 65535L, 65536L, 46340L, -46341L, CROFT_INT_MAX - 1, CROFT_INT_MAX};

/* Characters the parsing functions look for, so random text often holds
   something they read. */
static const char letters[] = "0123456789abcdefABCDEF%+/=-. \r\n\txyz~_";

/* The random number generator's state: xorshift32, so a seed gives the same
   numbers everywhere. */
static unsigned long state;

/* How many cases failed. */
static unsigned long failures = 0;

/* Every value a case allocated, freed once it's done, even when a broken
   check came back here half way through. */
static void *held[8];
static int held_count = 0;

/* The next random number, from 0 to 2 to the 32 less one. */
static unsigned long next(void)
{
    state ^= (state << 13) & 0xFFFFFFFFUL;
    state ^= state >> 17;
    state ^= (state << 5) & 0xFFFFFFFFUL;
    return state & 0xFFFFFFFFUL;
}

/* A random number from 0 to below. */
static unsigned long below(unsigned long most)
{
    return most == 0 ? 0 : next() % most;
}

/* A room size, usually one worth trying and sometimes any. */
static croft_length room(void)
{
    if (below(4) == 0) {
        return (croft_length) below(300);
    }
    if (LONG_LENGTHS && below(8) == 0) {
        return (croft_length) long_rooms[below(sizeof long_rooms / sizeof long_rooms[0])];
    }
    return (croft_length) rooms[below(sizeof rooms / sizeof rooms[0])];
}

/* A length at, just under or just over a room, or any length up to it. */
static croft_length length_near(croft_length limit)
{
    unsigned long length;
    switch (below(5)) {
    case 0:
        length = limit;
        break;
    case 1:
        length = limit == 0 ? 0 : limit - 1UL;
        break;
    case 2:
        length = limit + 1UL;
        break;
    case 3:
        length = below(limit + 1UL);
        break;
    default:
        length = below(2UL * limit + 3UL);
        break;
    }
    return (croft_length) (length > MOST ? MOST : length);
}

/* A number, usually one worth trying and sometimes any. */
static croft_int number(void)
{
    if (below(3) == 0) {
        return croft_int_from_bits(next());
    }
    return numbers[below(sizeof numbers / sizeof numbers[0])];
}

/* A place in a value of that length: at, just before or just past its end,
   below its start, or any number. */
static croft_int place(croft_length length)
{
    switch (below(4)) {
    case 0:
        return (croft_int) length_near(length);
    case 1:
        return (croft_int) length - 2 + (croft_int) below(4);
    case 2:
        return -1 - (croft_int) below(2);
    default:
        return number();
    }
}

/* size bytes that are freed when the case is done. Exactly size, so
   AddressSanitizer reports going past them; none at all for 0. */
static unsigned char *hold(unsigned long size)
{
    unsigned char *place = (unsigned char *) malloc(size == 0 ? 1 : size);
    if (place == NULL) {
        fputs("out of memory\n", stdout);
        abort();
    }
    held[held_count++] = place;
    return size == 0 ? place + 1 : place;
}

/* Frees what the last case allocated. */
static void let_go(void)
{
    while (held_count > 0) {
        free(held[--held_count]);
    }
}

/* length random characters, as a view. */
static croft_string_view text(croft_length length)
{
    char *characters = (char *) hold(length);
    croft_length index;
    for (index = 0; index < length; index++) {
        characters[index] = below(8) == 0 ? (char) below(256) : letters[below(sizeof letters - 1)];
    }
    return croft_string_view_from(characters, length);
}

/* length random bytes, as a view. */
static croft_bytes_view bytes(croft_length length)
{
    unsigned char *items = hold(length);
    croft_length index;
    for (index = 0; index < length; index++) {
        items[index] = (unsigned char) below(256);
    }
    return croft_bytes_view_from(items, length);
}

/* Says a case failed, and what it was. */
static void fail(const char *what, unsigned long detail)
{
    printf("%s (%lu)\n", what, detail);
    failures++;
}

/* Fails when a function wrote a length past its room. */
static void within(const char *what, croft_length length, croft_length capacity)
{
    if (length > capacity) {
        fail(what, (unsigned long) length);
    }
}

/* Fails unless the 16-bit functions give the text croft_int_to_string
   gives for the low 16 bits of value, as far as capacity holds, read as a
   whole number from 0 to 65535 and as one from -32767 to 32767. */
static void same_digits(croft_int value, char *out, croft_length capacity)
{
    char expected[12];
    croft_length expected_length;
    croft_length length;
    unsigned int natural = (unsigned int) ((unsigned long) value & 0xFFFFUL);
    int whole = (int) ((long) natural - 32768L);
    if (whole == -32768) {
        whole = -32767;
    }
    croft_int_to_string((croft_int) natural, expected, &expected_length, capacity < 11 ? capacity : 11);
    croft_u16_to_string(natural, out, &length, capacity);
    if (length != expected_length || memcmp(out, expected, length) != 0) {
        fail("u16 to string", (unsigned long) natural);
    }
    croft_int_to_string((croft_int) whole, expected, &expected_length, capacity < 11 ? capacity : 11);
    croft_i16_to_string(whole, out, &length, capacity);
    if (length != expected_length || memcmp(out, expected, length) != 0) {
        fail("i16 to string", (unsigned long) natural);
    }
}

/* Fails when a part isn't inside the text it was taken from. */
static void inside(const char *what, croft_string_view part, croft_string_view whole)
{
    if (part.text < whole.text || part.text + part.length > whole.text + whole.length) {
        fail(what, (unsigned long) part.length);
    }
}

/* One case for the string functions. */
static void strings(void)
{
    croft_length capacity = room();
    croft_string_view a = text(length_near(capacity));
    croft_string_view b = text(length_near((croft_length) (capacity - a.length)));
    char *out = (char *) hold(capacity);
    croft_length length = 0;
    croft_length at = 0;
    croft_length lines = 0;
    croft_int found;
    croft_int code;
    croft_string_view part;
    switch (below(21)) {
    case 0:
        croft_string_copy(a, out, &length, capacity);
        within("copy", length, capacity);
        break;
    case 1:
        croft_string_join(a, b, out, &length, capacity);
        within("join", length, capacity);
        break;
    case 2:
        /* Joined onto itself: a is already where the answer goes. */
        if (a.length <= capacity) {
            memcpy(out, a.text, a.length);
            croft_string_join(croft_string_view_from(out, a.length), b, out, &length, capacity);
            within("join in place", length, capacity);
        }
        break;
    case 3:
        length = (croft_length) below(capacity + 1UL);
        croft_string_append(b, out, &length, capacity);
        within("append", length, capacity);
        break;
    case 4:
        found = croft_string_find(a, b, place(a.length));
        if (found >= 0 && (found > a.length || b.length > a.length - found)) {
            fail("find", (unsigned long) found);
        }
        break;
    case 5:
        (void) croft_string_starts_with(a, b);
        (void) croft_string_ends_with(a, b);
        (void) croft_string_equal(a, b);
        (void) croft_string_compare(a, b);
        break;
    case 6:
        croft_string_to_upper(a, out, &length, capacity);
        within("to_upper", length, capacity);
        croft_string_to_lower(a, out, &length, capacity);
        within("to_lower", length, capacity);
        break;
    case 7:
        inside("trimmed", croft_string_trimmed(a), a);
        inside("part", croft_string_part(a, place(a.length), place(a.length)), a);
        break;
    case 8:
        croft_string_replace(a, text((croft_length) below(4)), b, out, &length, capacity);
        within("replace", length, capacity);
        break;
    case 9:
        croft_string_repeat(text((croft_length) below(5)), number(), out, &length, capacity);
        within("repeat", length, capacity);
        break;
    case 10:
        croft_string_pad(a, number(), text((croft_length) below(3)), (croft_bool) below(2), out, &length, capacity);
        within("pad", length, capacity);
        break;
    case 11:
        while (at < a.length) {
            part = croft_string_line(a, &at);
            inside("line", part, a);
            if (at > a.length || ++lines > a.length) {
                fail("line", (unsigned long) at);
                break;
            }
        }
        break;
    case 12:
        croft_int_to_string(number(), out, &length, capacity);
        within("int to string", length, capacity);
        same_digits(number(), out, capacity);
        croft_int_to_hex(number(), out, &length, capacity);
        within("int to hex", length, capacity);
        break;
    case 13:
        if (croft_string_code_at(a, place(a.length), &code) && (code < 0 || code > 255)) {
            fail("code_at", (unsigned long) code);
        }
        croft_string_from_code(below(2) ? (croft_int) below(256) : number(), out, &length, capacity);
        within("from_code", length, capacity);
        break;
    case 14:
        (void) croft_string_from_hex(a, &code);
        (void) croft_string_to_int(a, &code);
        (void) croft_string_to_decimal(a, (croft_int) (1 + below(6)), &code);
        break;
    case 15:
        croft_decimal_to_string(number(), (croft_int) (1 + below(6)), out, &length, capacity);
        within("decimal to string", length, capacity);
        break;
    case 16:
        croft_float_to_string((double) number() * (below(2) ? 1e-3 : 1e30), out, &length, capacity);
        within("float to string", length, capacity);
        break;
    case 17:
        croft_string_percent_encode(a, out, &length, capacity);
        within("percent encode", length, capacity);
        croft_string_percent_decode(a, out, &length, capacity);
        within("percent decode", length, capacity);
        break;
    case 18:
        croft_format_pad(a, room(), (croft_bool) below(2), letters[below(sizeof letters - 1)],
                         "<>^="[below(4)], room(), out, &length, capacity);
        within("format pad", length, capacity);
        break;
    case 19:
        croft_int_to_digits(number(), (int) "\002\012\020\003"[below(4)], (croft_bool) below(2), out, &length, capacity);
        within("int to digits", length, capacity);
        croft_float_to_fixed((double) number() * (below(2) ? 1e-3 : 1e300), (int) number() % 40, out, &length, capacity);
        within("float to fixed", length, capacity);
        break;
    default:
        croft_string_to_bytes(a, (unsigned char *) out, &length, capacity);
        within("to bytes", length, capacity);
        break;
    }
}

/* One case for the Bytes functions, Std.Encoding among them. */
static void values(void)
{
    croft_length capacity = room();
    croft_bytes_view a = bytes(length_near(capacity));
    croft_bytes_view b = bytes(length_near((croft_length) (capacity - a.length)));
    unsigned char *out = hold(capacity);
    croft_length length = 0;
    croft_int got;
    switch (below(12)) {
    case 0:
        croft_bytes_copy(a, out, &length, capacity);
        within("bytes copy", length, capacity);
        (void) croft_bytes_equal(a, b);
        break;
    case 1:
        croft_bytes_join(a, b, out, &length, capacity);
        within("bytes join", length, capacity);
        break;
    case 2:
        if (a.length <= capacity) {
            memcpy(out, a.items, a.length);
            croft_bytes_join(croft_bytes_view_from(out, a.length), b, out, &length, capacity);
            within("bytes join in place", length, capacity);
        }
        break;
    case 3:
        length = (croft_length) below(capacity + 1UL);
        croft_bytes_append(b, out, &length, capacity);
        within("bytes append", length, capacity);
        break;
    case 4:
        if (croft_bytes_get(a, place(a.length), &got) && (got < 0 || got > 255)) {
            fail("bytes get", (unsigned long) got);
        }
        if (croft_bytes_get_u16(a, place(a.length), (croft_bool) below(2), &got) && (got < 0 || got > 65535L)) {
            fail("bytes get_u16", (unsigned long) got);
        }
        break;
    case 5:
        croft_bytes_add(a, below(2) ? (croft_int) below(256) : number(), out, &length, capacity);
        within("bytes add", length, capacity);
        break;
    case 6:
        croft_bytes_set(a, place(a.length), below(2) ? (croft_int) below(256) : number(), out, &length, capacity);
        within("bytes set", length, capacity);
        break;
    case 7:
        croft_bytes_add_u16(a, below(2) ? (croft_int) below(65536L) : number(), (croft_bool) below(2), out, &length,
                            capacity);
        within("bytes add_u16", length, capacity);
        break;
    case 8:
        croft_bytes_slice(a, place(a.length), place(a.length), out, &length, capacity);
        within("bytes slice", length, capacity);
        break;
    case 9:
        croft_bytes_to_text(a, (char *) out, &length, capacity);
        within("bytes to text", length, capacity);
        break;
    case 10:
        croft_bytes_to_hex(a, (char *) out, &length, capacity);
        within("to hex", length, capacity);
        (void) croft_bytes_from_hex(text((croft_length) (2 * below(capacity + 2UL))), out, &length, capacity);
        within("from hex", length, capacity);
        (void) croft_bytes_crc16(a);
        (void) croft_bytes_crc32(a);
        break;
    default:
        croft_bytes_to_base64(a, (char *) out, &length, capacity);
        within("to base64", length, capacity);
        (void) croft_bytes_from_base64(text((croft_length) (4 * below(capacity / 2UL + 2UL))), out, &length, capacity);
        within("from base64", length, capacity);
        break;
    }
}

/* One case for writing a save and reading it back, and for reading saves
   cut short or made of random bytes. */
static void saves(void)
{
    croft_length capacity = room();
    unsigned char *items = hold(capacity);
    croft_length length = 0;
    croft_bytes_writer writer;
    croft_string_view written = text((croft_length) below(40));
    croft_bytes_view saved;
    croft_length at = 0;
    croft_length room_left = (croft_length) below(40);
    char *read = (char *) hold(room_left);
    croft_length read_length;
    croft_int whole;
    croft_u8 byte;
    croft_length count;
    int step;
    croft_bytes_writer_to(items, &length, capacity, &writer);
    for (step = 0; step < 6; step++) {
        switch (below(5)) {
        case 0:
            (void) croft_bytes_put_int(&writer, number());
            break;
        case 1:
            (void) croft_bytes_put_byte(&writer, (croft_u8) below(256));
            break;
        case 2:
            (void) croft_bytes_put_length(&writer, (croft_length) below(MOST_SAVED + 1UL));
            break;
        case 3:
            (void) croft_bytes_put_string(&writer, written);
            break;
        default:
            (void) croft_bytes_put_bytes(&writer, croft_bytes_view_from((const unsigned char *) written.text,
                                                                        written.length));
            break;
        }
        within("save", length, capacity);
    }
    saved = below(2) ? croft_bytes_view_from(items, (croft_length) below(length + 1UL)) : bytes(length_near(capacity));
    for (step = 0; step < 8 && at < saved.length; step++) {
        switch (below(5)) {
        case 0:
            (void) croft_bytes_take_int(saved, &at, &whole);
            break;
        case 1:
            (void) croft_bytes_take_byte(saved, &at, &byte);
            break;
        case 2:
            (void) croft_bytes_take_length(saved, &at, &count);
            break;
        case 3:
            if (croft_bytes_take_string(saved, &at, read, &read_length, room_left)) {
                within("take string", read_length, room_left);
            }
            break;
        default:
            if (croft_bytes_take_bytes(saved, &at, (unsigned char *) read, &read_length, room_left)) {
                within("take bytes", read_length, room_left);
            }
            break;
        }
        within("read place", at, saved.length);
    }
}

/* The answer a + b, a - b or a * b in a double, which holds any sum or
   difference of two croft_ints exactly, and a product exactly up to 2 to
   the 53, far past where 32 bits end. */
static double exact(int operation, croft_int a, croft_int b)
{
    switch (operation) {
    case 0:
        return (double) a + (double) b;
    case 1:
        return (double) a - (double) b;
    default:
        return (double) a * (double) b;
    }
}

/* Whether an answer fits in 32 bits. */
static int fits(double answer)
{
    return answer >= -2147483648.0 && answer <= 2147483647.0;
}

/* The two numbers and the operation the current number case works on. */
static croft_int left;
static croft_int right;
static int operation;
static croft_int answer;

/* Works out the current number case, which may stop it. */
static void work_out(void)
{
    switch (operation) {
    case 0:
        answer = croft_int_add(left, right);
        break;
    case 1:
        answer = croft_int_subtract(left, right);
        break;
    case 2:
        answer = croft_int_multiply(left, right);
        break;
    case 3:
        answer = croft_int_divide(left, right);
        break;
    case 4:
        answer = croft_int_remainder(left, right);
        break;
    case 5:
        answer = croft_int_negate(left);
        break;
    case 6:
        answer = croft_int_abs(left);
        break;
    case 7:
        answer = croft_int_pow(left, (croft_int) below(40) - 4);
        break;
    case 8:
        answer = croft_int_clamp(left, right, number());
        break;
    case 9:
        answer = croft_int_shift_left(left, (croft_int) below(32));
        break;
    case 10:
        answer = croft_decimal_multiply(left, right, (croft_int) (below(2) ? 100 : 1000000L));
        break;
    case 11:
        answer = croft_decimal_divide(left, right, (croft_int) (below(2) ? 100 : 1000000L));
        break;
    default:
        answer = croft_divide_even(left, right);
        break;
    }
}

/* Whether working out the current number case stopped it, as a checked
   build stops the program. */
static int stops(void)
{
    if (setjmp(stopped) == 0) {
        work_out();
        return 0;
    }
    return 1;
}

/* One case for the arithmetic. Adding, taking away, multiplying, negating
   and dividing must stop exactly when the answer doesn't fit, and otherwise
   give what Std.Numbers' checked arithmetic gives. */
static void arithmetic(void)
{
    croft_int checked = 0;
    int fit = 1;
    int stopping;
    left = number();
    right = number();
    operation = (int) below(13);
    if (operation <= 2) {
        fit = fits(exact(operation, left, right));
        if (operation == 0 && croft_int_checked_add(left, right, &checked) != fit) {
            fail("checked add", (unsigned long) left);
        }
        if (operation == 1 && croft_int_checked_subtract(left, right, &checked) != fit) {
            fail("checked subtract", (unsigned long) left);
        }
        if (operation == 2 && croft_int_checked_multiply(left, right, &checked) != fit) {
            fail("checked multiply", (unsigned long) left);
        }
    }
    if (operation == 3) {
        fit = right != 0 && !(left == CROFT_INT_MIN && right == -1);
    }
    if (operation == 4) {
        fit = right != 0;
    }
    if (operation == 5 || operation == 6) {
        fit = left != CROFT_INT_MIN;
    }
    stopping = stops();
    if (operation > 6) {
        return;
    }
    if (stopping == fit) {
        fail(stopping ? "stopped though it fits" : "didn't stop though it doesn't fit", (unsigned long) operation);
    }
    if (operation <= 2 && fit && !stopping && answer != checked) {
        fail("answer differs from checked arithmetic", (unsigned long) operation);
    }
}

/* The kind of case running. */
static void (*kind)(void);

/* Runs one case of the kind given, coming back here if a check breaks. */
static void one_case(void (*next_kind)(void))
{
    kind = next_kind;
    if (setjmp(stopped) == 0) {
        kind();
    }
    let_go();
}

int main(int count, char **arguments)
{
    unsigned long cases;
    unsigned long index;
    if (count < 3) {
        fputs("runtime_fuzz SEED CASES\n", stdout);
        return 2;
    }
    state = strtoul(arguments[1], NULL, 10) & 0xFFFFFFFFUL;
    if (state == 0) {
        state = 1;
    }
    cases = strtoul(arguments[2], NULL, 10);
    for (index = 0; index < cases; index++) {
        switch (index % 4) {
        case 0:
            one_case(strings);
            break;
        case 1:
            one_case(values);
            break;
        case 2:
            one_case(saves);
            break;
        default:
            one_case(arithmetic);
            break;
        }
    }
    printf("%lu cases, %lu failed\n", cases, failures);
    return failures == 0 ? 0 : 1;
}
