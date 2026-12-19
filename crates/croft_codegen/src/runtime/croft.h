/* The Croft runtime. Every generated program includes this header.
   Written in C89 so it builds with cc65, z88dk and old Atari ST compilers. */
#ifndef CROFT_H
#define CROFT_H

#include <limits.h>

/* A whole number has exactly 32 bits on every machine: an int where an int
   has 32 bits, as on most desktops, and a long where it has only 16. */
#if INT_MAX == 2147483647
typedef int croft_int;
#elif LONG_MAX == 2147483647L
typedef long croft_int;
#else
#error "Croft needs an int or a long of exactly 32 bits"
#endif

#define CROFT_INT_MAX ((croft_int) 2147483647L)
#define CROFT_INT_MIN (-CROFT_INT_MAX - 1)

/* An unsigned type of at least 64 bits, where the compiler has one: an
   unsigned long that wide, as on most 64-bit desktops, or a C99 compiler's
   unsigned long long. Multiplying and dividing decimals use it to work out
   a 64-bit product in one step; without it they go a byte at a time. C89
   has no long long, so a build with -std=c89 only gets the first, and an
   8-bit or 16-bit machine (16-bit int) never gets the second: there it's a
   library routine that costs more code than it saves time. */
#if ULONG_MAX > 0xFFFFFFFFUL
#define CROFT_WIDE unsigned long
#elif defined(ULLONG_MAX) && INT_MAX > 32767 && defined(__STDC_VERSION__) && __STDC_VERSION__ >= 199901L
#define CROFT_WIDE unsigned long long
#endif

typedef unsigned char croft_bool;
typedef unsigned char croft_unit;
typedef unsigned char croft_u8;
typedef signed char croft_i8;
typedef unsigned short croft_u16;
typedef short croft_i16;
typedef croft_int croft_i32;

/* A whole-number parameter whose Range fits a narrower type, once it's been
   checked, and a whole number with such a Range given to native C, whose
   prototype in program.h names these. Where int has 16 bits (the Z80) it's kept in that type, so its
   arithmetic is worked out in an int rather than a 32-bit long. Where int
   is wider, a narrow type would only add conversions, so it's a croft_int. */
#if INT_MAX > 32767
typedef croft_int croft_ranged_u8;
typedef croft_int croft_ranged_i8;
typedef croft_int croft_ranged_u16;
typedef croft_int croft_ranged_i16;
#else
typedef croft_u8 croft_ranged_u8;
typedef croft_i8 croft_ranged_i8;
typedef croft_u16 croft_ranged_u16;
typedef croft_i16 croft_ranged_i16;
#endif

/* The length of a string, Bytes, list, map or set, the room it has, and a
   place in one. Every length in the runtime and the generated C is one of
   these, so a target is given one width for them all here. */
typedef croft_u16 croft_length;

#ifndef CROFT_STRING_CAPACITY
#define CROFT_STRING_CAPACITY 32
#endif

typedef struct {
    croft_length length;
    char text[CROFT_STRING_CAPACITY];
} croft_string;

/* Text borrowed for the length of a call, without copying it: a string
   literal, a string parameter, or the characters of a string kept elsewhere.
   Every string passed into a function arrives as one of these. */
typedef struct {
    const char *text;
    croft_length length;
} croft_string_view;

/* Every string, a full croft_string or a croft_text_N of its own size, has
   a length and its characters. A string is read through CROFT_VIEW, and
   written by a runtime function given CROFT_OUT: where its characters go,
   where its length goes, and how many characters there is room for. */
#define CROFT_VIEW(s) croft_string_view_from((s).text, (s).length)
#define CROFT_OUT(s) (s).text, &(s).length, (croft_length) sizeof ((s).text)

#ifndef CROFT_BYTES_CAPACITY
#define CROFT_BYTES_CAPACITY 64
#endif

typedef struct {
    croft_length length;
    unsigned char items[CROFT_BYTES_CAPACITY];
} croft_bytes;

/* Bytes borrowed for the length of a call, as croft_string_view borrows
   text: the values of a full croft_bytes, or of a croft_bytes_N kept in a
   size of its own. A Bytes is read through CROFT_BYTES_VIEW, and written by
   a runtime function given CROFT_BYTES_OUT: where its values go, where its
   length goes, and how many values there is room for. */
typedef struct {
    const unsigned char *items;
    croft_length length;
} croft_bytes_view;

#define CROFT_BYTES_VIEW(b) croft_bytes_view_from((b).items, (b).length)
#define CROFT_BYTES_OUT(b) (b).items, &(b).length, (croft_length) sizeof ((b).items)

/* Where a save is written: the values of Bytes of any size, where their
   length goes, and how many values there is room for. */
typedef struct {
    unsigned char *items;
    croft_length *length;
    croft_length capacity;
} croft_bytes_writer;

#define CROFT_MAX(a, b) ((a) > (b) ? (a) : (b))
#define CROFT_MIN(a, b) ((a) < (b) ? (a) : (b))
/* Only for a number known not to be the lowest; croft_int_abs checks. */
#define CROFT_ABS(a) ((a) < 0 ? -(a) : (a))
/* -1, 0 or 1, for a number of any type. */
#define CROFT_SIGN(a) ((a) > 0 ? 1 : ((a) < 0 ? -1 : 0))
/* Wraps around in 32 bits, as croft_int_shift_left says. */
#define CROFT_SHIFT_LEFT(value, amount) croft_int_shift_left(value, amount)
/* C89 leaves shifting a negative number right up to the compiler, so the
   sign is kept by hand: ~ makes it positive, and ~ again after the shift. */
#define CROFT_SHIFT_RIGHT(value, amount) \
    ((croft_int) ((value) < 0 ? ~(~(value) >> (amount)) : (value) >> (amount)))

/* Leaves a loop that looks through a list once the answer is known, as
   `find`, `any`, `all`, `contains` and `index_of` do. Each still tests
   whether it has its answer, so going on gives back the same. zsdcc,
   z88dk's compiler, writes a long function larger for a `break` out of a
   loop, so there it goes on through the rest of the items. */
#ifdef __Z88DK
#define CROFT_END_SEARCH
#else
#define CROFT_END_SEARCH break
#endif

/* Whether the string s has room for one more character, so a part of one
   character is written straight onto its end. On z88dk it's 0, so the
   line it guards goes, an 8-bit build keeps its size, and every part is
   added through croft_string_append as before. */
#ifdef __Z88DK
#define CROFT_HAS_ROOM(s) 0
#else
#define CROFT_HAS_ROOM(s) ((s).length < (croft_length) sizeof ((s).text))
#endif

/* The slot a key's hash points to first in a large map's or set's hash
   index of 1 << (32 - shift) slots: the top bits of the hash's low 32 bits
   times 2654435761 (Knuth's multiplier), so keys that are close together,
   or that differ only in their high bits, land far apart. */
#define CROFT_SLOT(hash, shift) \
    ((croft_length) ((((unsigned long) (hash) * 2654435761UL) & 0xFFFFFFFFUL) >> (shift)))

/* Stops the program when a contract is broken. GCC, Clang and SDCC are
   told it never comes back, which they can't see from program.c: after a
   check they then know it passed, so the code past it can skip a second
   test and loops can be vectorised, and SDCC leaves out what a call that
   came back would need.

   z88dk's zsdcc is given the message in the HL register
   (__z88dk_fastcall), which saves a byte at every check. */
#if defined(__SDCC) && defined(__Z88DK)
#define CROFT_FAIL_CALL __z88dk_fastcall
#else
#define CROFT_FAIL_CALL
#endif

#if defined(__GNUC__)
__attribute__((noreturn))
#elif defined(__SDCC)
_Noreturn
#endif
void croft_fail(const char *message) CROFT_FAIL_CALL;

/* A Commodore, built by cc65 for that machine (__CBM__), or for no machine
   in particular (-t none) with __C64__ or __PLUS4__ defined by hand, where
   croft_fail prints through the KERNAL. cbm_k_bsout is cc65's call to the
   KERNAL's CHROUT, from cbm.h, which a build for no machine can't include. */
#if defined(__CC65__) && (defined(__CBM__) || defined(__C64__) || defined(__PLUS4__))
#define CROFT_CBM
void cbm_k_bsout(unsigned char character);
#endif

/* Stops the program when a check made while it runs fails: a constraint
   the compiler couldn't work out, or a value with no room left. */
#define CROFT_CHECK(condition, message) if (!(condition)) croft_fail(message)

/* Tells the C compiler that a condition holds, with no check, where every
   call has already checked it: a parameter's `Range` that every caller
   proved. GCC and Clang can then use it as they would a check's. Other
   compilers are told nothing. */
#if defined(__clang__) || (defined(__GNUC__) && (__GNUC__ > 4 || (__GNUC__ == 4 && __GNUC_MINOR__ >= 5)))
#define CROFT_ASSUME(condition) if (!(condition)) __builtin_unreachable()
#else
#define CROFT_ASSUME(condition)
#endif

/* Sets every byte of a value to zero, so unused parts are never read unset. */
void croft_clear(void *value, unsigned int size);
void croft_copy(void *to, const void *from, unsigned int size);

/* Sets to zero the bytes of an items array, `size` bytes in all, past its
   first `length` items of `item_size` bytes each. A list, set or map copied
   whole then reads no slot that was never written, and one that's full
   clears nothing. */
void croft_clear_unused(void *items, unsigned int size, unsigned int item_size, croft_length length);

void croft_string_set(const char *text, char *out, croft_length *length, croft_length capacity);
croft_string_view croft_string_view_from(const char *text, croft_length length);
croft_bool croft_string_copy(croft_string_view text, char *out, croft_length *length, croft_length capacity);
croft_bool croft_string_equal(croft_string_view a, croft_string_view b);
unsigned long croft_string_hash(croft_string_view text);
void croft_string_join(croft_string_view a, croft_string_view b, char *out, croft_length *length, croft_length capacity);
croft_bool croft_string_append(croft_string_view text, char *out, croft_length *length, croft_length capacity);
croft_int croft_string_find(croft_string_view text, croft_string_view part, croft_int from);
croft_bool croft_string_starts_with(croft_string_view text, croft_string_view part);
croft_bool croft_string_ends_with(croft_string_view text, croft_string_view part);
void croft_string_to_upper(croft_string_view text, char *out, croft_length *length, croft_length capacity);
void croft_string_to_lower(croft_string_view text, char *out, croft_length *length, croft_length capacity);
croft_string_view croft_string_trimmed(croft_string_view text);
croft_string_view croft_string_part(croft_string_view text, croft_int start, croft_int end);
void croft_string_replace(croft_string_view text, croft_string_view from, croft_string_view to, char *out,
                          croft_length *length, croft_length capacity);
void croft_string_repeat(croft_string_view text, croft_int count, char *out, croft_length *length, croft_length capacity);
void croft_string_pad(croft_string_view text, croft_int width, croft_string_view fill, croft_bool before, char *out,
                      croft_length *length, croft_length capacity);
croft_string_view croft_string_line(croft_string_view text, croft_length *at);
int croft_string_compare(croft_string_view a, croft_string_view b);
void croft_int_to_string(croft_int value, char *out, croft_length *length, croft_length capacity);
void croft_u16_to_string(unsigned int value, char *out, croft_length *length, croft_length capacity);
void croft_i16_to_string(int value, char *out, croft_length *length, croft_length capacity);
croft_bool croft_string_code_at(croft_string_view text, croft_int index, croft_int *out);
void croft_string_from_code(croft_int code, char *out, croft_length *length, croft_length capacity);
void croft_int_to_hex(croft_int value, char *out, croft_length *length, croft_length capacity);
void croft_int_to_digits(croft_int value, int base, croft_bool upper, char *out, croft_length *length, croft_length capacity);
void croft_float_to_fixed(double value, int places, char *out, croft_length *length, croft_length capacity);
void croft_format_pad(croft_string_view text, croft_u16 cut, croft_bool plus, char fill, char align, croft_u16 width, char *out, croft_length *length, croft_length capacity);
croft_bool croft_string_from_hex(croft_string_view text, croft_int *out);

/* Arithmetic that may go past 32 bits, or divide by zero, stops the
   program, saying which: a whole number, or the smallest units of a
   decimal, that would need more. */
#define CROFT_WHOLE_TOO_BIG "a whole number doesn't fit in 32 bits"
#define CROFT_DECIMAL_TOO_BIG "a decimal doesn't fit in 32 bits"

croft_int croft_int_from_bits(unsigned long bits);
unsigned long croft_int_magnitude(croft_int value);
croft_int croft_int_add(croft_int a, croft_int b);
croft_int croft_int_subtract(croft_int a, croft_int b);
croft_bool croft_int_multiply_fits(croft_int a, croft_int b);
croft_int croft_int_multiply(croft_int a, croft_int b);
croft_int croft_int_divide(croft_int a, croft_int b);
croft_int croft_int_remainder(croft_int a, croft_int b);
croft_int croft_int_negate(croft_int a);
croft_int croft_int_abs(croft_int a);
croft_int croft_int_pow(croft_int base, croft_int exponent);
croft_int croft_int_clamp(croft_int number, croft_int low, croft_int high);
double croft_float_clamp(double number, double low, double high);
double croft_float_sqrt(double number);
croft_int croft_float_round(double number);
croft_int croft_float_floor(double number);
void croft_float_to_string(double value, char *out, croft_length *length, croft_length capacity);
unsigned long croft_float_hash(double value);
croft_bool croft_int_checked_add(croft_int a, croft_int b, croft_int *out);
croft_bool croft_int_checked_subtract(croft_int a, croft_int b, croft_int *out);
croft_bool croft_int_checked_multiply(croft_int a, croft_int b, croft_int *out);
croft_int croft_int_shift_left(croft_int value, croft_int amount);

/* Decimals are kept as whole numbers of their smallest units, and checked
   the same way, but say a decimal is what doesn't fit. */
croft_int croft_decimal_add(croft_int a, croft_int b);
croft_int croft_decimal_subtract(croft_int a, croft_int b);
croft_int croft_decimal_scale(croft_int a, croft_int b);
croft_int croft_decimal_negate(croft_int a);
croft_int croft_divide_even(croft_int numerator, croft_int denominator);
croft_int croft_decimal_multiply(croft_int a, croft_int b, croft_int scale);
croft_int croft_decimal_divide(croft_int a, croft_int b, croft_int scale);
void croft_decimal_to_string(croft_int value, croft_int places, char *out, croft_length *length, croft_length capacity);
croft_bool croft_string_to_decimal(croft_string_view text, croft_int places, croft_int *out);

croft_bytes_view croft_bytes_view_from(const unsigned char *items, croft_length length);
croft_bool croft_bytes_copy(croft_bytes_view bytes, unsigned char *out, croft_length *length, croft_length capacity);
croft_bool croft_bytes_append(croft_bytes_view bytes, unsigned char *out, croft_length *length, croft_length capacity);
croft_bool croft_bytes_equal(croft_bytes_view a, croft_bytes_view b);
unsigned long croft_bytes_hash(croft_bytes_view bytes);
void croft_bytes_join(croft_bytes_view a, croft_bytes_view b, unsigned char *out, croft_length *length, croft_length capacity);
croft_bool croft_bytes_get(croft_bytes_view bytes, croft_int index, croft_int *out);
unsigned char croft_byte(croft_int number);
void croft_bytes_add(croft_bytes_view bytes, croft_int byte, unsigned char *out, croft_length *length, croft_length capacity);
void croft_bytes_set(croft_bytes_view bytes, croft_int index, croft_int byte, unsigned char *out, croft_length *length,
                     croft_length capacity);
croft_bool croft_bytes_get_u16(croft_bytes_view bytes, croft_int index, croft_bool big, croft_int *out);
void croft_bytes_add_u16(croft_bytes_view bytes, croft_int value, croft_bool big, unsigned char *out,
                         croft_length *length, croft_length capacity);
void croft_bytes_slice(croft_bytes_view bytes, croft_int start, croft_int end, unsigned char *out, croft_length *length,
                       croft_length capacity);
void croft_bytes_to_text(croft_bytes_view bytes, char *out, croft_length *length, croft_length capacity);
void croft_string_to_bytes(croft_string_view text, unsigned char *out, croft_length *length, croft_length capacity);
void croft_bytes_writer_to(unsigned char *items, croft_length *length, croft_length capacity, croft_bytes_writer *out);
croft_bool croft_bytes_put_int(croft_bytes_writer *out, croft_int value);
croft_bool croft_bytes_take_int(croft_bytes_view in, croft_length *at, croft_int *out);
croft_bool croft_bytes_put_byte(croft_bytes_writer *out, croft_u8 value);
croft_bool croft_bytes_take_byte(croft_bytes_view in, croft_length *at, croft_u8 *out);
croft_bool croft_bytes_put_length(croft_bytes_writer *out, croft_length length);
croft_bool croft_bytes_take_length(croft_bytes_view in, croft_length *at, croft_length *out);
croft_bool croft_bytes_put_string(croft_bytes_writer *out, croft_string_view text);
croft_bool croft_bytes_take_string(croft_bytes_view in, croft_length *at, char *text, croft_length *length,
                                   croft_length capacity);
croft_bool croft_bytes_put_bytes(croft_bytes_writer *out, croft_bytes_view bytes);
croft_bool croft_bytes_take_bytes(croft_bytes_view in, croft_length *at, unsigned char *items, croft_length *length,
                                  croft_length capacity);
/* The most characters in a storage key, the KEY_LENGTH of croft_analysis. */
#define CROFT_KEY_LENGTH 8
void croft_storage_key(const char *prefix, croft_int identity, const char *too_long, croft_string *out);

croft_bool croft_string_to_int(croft_string_view text, croft_int *out);

void croft_arguments_set(int count, char **values);
croft_int croft_argument_count(void);
void croft_argument(croft_int index, char *out, croft_length *length, croft_length capacity);

/* The built-in Console port: prints a line, writes text or bytes without
   starting a line, prints a line on the error output, and reads a line. */
void croft_console_print(croft_string_view text, croft_unit *out);
void croft_console_write(croft_string_view text, croft_unit *out);
void croft_console_write_bytes(croft_bytes_view bytes, croft_unit *out);
void croft_console_print_error(croft_string_view text, croft_unit *out);
void croft_console_read_line(croft_bool *present, char *out, croft_length *length, croft_length capacity);

/* The built-in Environment port: the value of an environment variable. */
void croft_environment_get(croft_string_view name, croft_bool *present, char *out, croft_length *length,
                           croft_length capacity);

/* The built-in Process port: stops the program with an exit code. */
void croft_process_exit(croft_int code, croft_unit *out);

/* Std.Encoding: hex, base64, percent-encoding and checksums. */
void croft_bytes_to_hex(croft_bytes_view bytes, char *out, croft_length *length, croft_length capacity);
croft_bool croft_bytes_from_hex(croft_string_view text, unsigned char *out, croft_length *length, croft_length capacity);
void croft_bytes_to_base64(croft_bytes_view bytes, char *out, croft_length *length, croft_length capacity);
croft_bool croft_bytes_from_base64(croft_string_view text, unsigned char *out, croft_length *length, croft_length capacity);
void croft_string_percent_encode(croft_string_view text, char *out, croft_length *length, croft_length capacity);
croft_bool croft_string_percent_decode(croft_string_view text, char *out, croft_length *length, croft_length capacity);
croft_int croft_bytes_crc16(croft_bytes_view bytes);
croft_int croft_bytes_crc32(croft_bytes_view bytes);

/* `debug`: where a value being written out has got to on its line, how
   many parts deep it is, and whether it's only being measured, to see if
   it fits on one line. */
#define CROFT_DEBUG_WIDTH 80
#define CROFT_DEBUG_FLAT 0
#define CROFT_DEBUG_FITS 1
#define CROFT_DEBUG_BROKEN 2

typedef struct {
    croft_u16 column;
    croft_u16 depth;
    croft_bool measuring;
    croft_bool flat;
    croft_bool too_long;
} croft_debug;

/* Writes one value for `debug`, given where it is. */
typedef void (*croft_debug_writer)(const void *value, croft_debug *debug);

/* Whether a value is still worth writing: one being measured stops once
   it's known not to fit. */
#define CROFT_DEBUG_GOING(debug) (!((debug)->measuring && (debug)->too_long))

extern croft_debug croft_debug_state;
void croft_debug_chars(croft_debug *debug, const char *text, croft_length count);
void croft_debug_text(croft_debug *debug, const char *text);
void croft_debug_new_line(croft_debug *debug);
croft_u8 croft_debug_open(croft_debug *debug, const char *open, croft_debug_writer write, const void *value, croft_length count);
void croft_debug_part(croft_debug *debug, croft_u8 layout, croft_length index, croft_bool record);
void croft_debug_close(croft_debug *debug, croft_u8 layout, const char *close, croft_bool record);
void croft_debug_int(croft_int value, croft_debug *debug);
void croft_debug_decimal(croft_int value, croft_int places, croft_debug *debug);
void croft_debug_float(double value, croft_debug *debug);
void croft_debug_bool(croft_bool value, croft_debug *debug);
void croft_debug_string(croft_string_view text, croft_debug *debug);
void croft_debug_bytes_values(const void *value, croft_debug *debug);
void croft_debug_bytes(croft_bytes_view bytes, croft_debug *debug);
void croft_debug_start(const char *where);
void croft_debug_end(void);
void croft_debug_stop(void);

#endif
