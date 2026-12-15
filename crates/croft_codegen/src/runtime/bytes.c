
/* Bytes: a length and values from 0 to 255, read through a croft_bytes_view
   and written through CROFT_BYTES_OUT, so any size can be read or written. */

croft_bytes_view croft_bytes_view_from(const unsigned char *items, croft_length length)
{
    croft_bytes_view view;
    view.items = items;
    view.length = length;
    return view;
}

/* Copies as many values as fit, forwards, so out may be where bytes is
   borrowed from. Gives back whether all of them fitted. */
croft_bool croft_bytes_copy(croft_bytes_view bytes, unsigned char *out, croft_length *length, croft_length capacity)
{
    croft_length index;
    croft_length count = bytes.length < capacity ? bytes.length : capacity;
    for (index = 0; index < count; index++) {
        out[index] = bytes.items[index];
    }
    *length = count;
    return bytes.length <= capacity;
}

/* Adds bytes to the end of the Bytes at out, which holds *length values
   and has room for capacity. What doesn't fit is left off, and then it
   gives 0. */
croft_bool croft_bytes_append(croft_bytes_view bytes, unsigned char *out, croft_length *length, croft_length capacity)
{
    croft_length added;
    croft_bool fits = croft_bytes_copy(bytes, out + *length, &added, (croft_length) (capacity - *length));
    *length = (croft_length) (*length + added);
    return fits;
}

croft_bool croft_bytes_equal(croft_bytes_view a, croft_bytes_view b)
{
    croft_length index;
    if (a.length != b.length) {
        return 0;
    }
    for (index = 0; index < a.length; index++) {
        if (a.items[index] != b.items[index]) {
            return 0;
        }
    }
    return 1;
}

/* A hash of bytes' values, the same for any two equal Bytes, as
   croft_string_hash gives for text. */
unsigned long croft_bytes_hash(croft_bytes_view bytes)
{
    unsigned long hash = 5381;
    croft_length index;
    for (index = 0; index < bytes.length; index++) {
        hash = (hash << 5) + hash + bytes.items[index];
    }
    return hash;
}

/* a and then b. The values of b are copied last to first, and a only when
   it is somewhere else, so out may be where a is borrowed from. The lengths
   are compared without adding them: on a 16-bit int the sum could wrap. */
void croft_bytes_join(croft_bytes_view a, croft_bytes_view b, unsigned char *out, croft_length *length, croft_length capacity)
{
    croft_length index;
    croft_length kept = a.length < capacity ? a.length : capacity;
    croft_length added = b.length < capacity - kept ? b.length : (croft_length) (capacity - kept);
    for (index = added; index > 0; index--) {
        out[kept + index - 1] = b.items[index - 1];
    }
    if (a.items != out) {
        for (index = 0; index < kept; index++) {
            out[index] = a.items[index];
        }
    }
    *length = (croft_length) (kept + added);
    CROFT_CHECK(a.length <= capacity && b.length <= capacity - a.length,
                "joined bytes are longer than bytes can hold");
}

croft_bool croft_bytes_get(croft_bytes_view bytes, croft_int index, croft_int *out)
{
    if (index < 0 || index >= (croft_int) bytes.length) {
        *out = 0;
        return 0;
    }
    *out = bytes.items[index];
    return 1;
}

/* number as a byte: it must be from 0 to 255, and without checks only its
   low 8 bits are kept. */
unsigned char croft_byte(croft_int number)
{
    CROFT_CHECK(number >= 0 && number <= 255, "a byte is from 0 to 255");
    return (unsigned char) number;
}

void croft_bytes_add(croft_bytes_view bytes, croft_int byte, unsigned char *out, croft_length *length, croft_length capacity)
{
    unsigned char kept;
    croft_bytes_copy(bytes, out, length, capacity);
    kept = croft_byte(byte);
    CROFT_CHECK(bytes.length < capacity, "bytes are full");
    if (bytes.length < capacity) {
        out[*length] = kept;
        (*length)++;
    }
}

/* The bytes with the one at index changed, or as they were when there is no
   byte there. */
void croft_bytes_set(croft_bytes_view bytes, croft_int index, croft_int byte, unsigned char *out, croft_length *length,
                     croft_length capacity)
{
    unsigned char kept;
    croft_bytes_copy(bytes, out, length, capacity);
    kept = croft_byte(byte);
    if (index >= 0 && index < (croft_int) *length) {
        out[index] = kept;
    }
}

/* The number from 0 to 65535 in the two bytes at index, the high byte first
   when big is set. The last place two bytes start at is found by taking 1
   from the length, never by adding 1 to index, which overflows at the
   largest Int. */
croft_bool croft_bytes_get_u16(croft_bytes_view bytes, croft_int index, croft_bool big, croft_int *out)
{
    croft_int first;
    croft_int second;
    if (index < 0 || index >= (croft_int) bytes.length - 1) {
        *out = 0;
        return 0;
    }
    first = bytes.items[index];
    second = bytes.items[index + 1];
    *out = big ? (first << 8) | second : (second << 8) | first;
    return 1;
}

/* The bytes with a number from 0 to 65535 added in two, the high byte first
   when big is set. The room left is found by taking the length from the
   capacity, since adding 2 to the length could wrap on a 16-bit int. */
void croft_bytes_add_u16(croft_bytes_view bytes, croft_int value, croft_bool big, unsigned char *out,
                         croft_length *length, croft_length capacity)
{
    unsigned char high = (unsigned char) ((value >> 8) & 0xFF);
    unsigned char low = (unsigned char) (value & 0xFF);
    croft_bool fits = bytes.length <= capacity && capacity - bytes.length >= 2;
    croft_bytes_copy(bytes, out, length, capacity);
    CROFT_CHECK(value >= 0 && value <= 65535, "a number in two bytes is from 0 to 65535");
    CROFT_CHECK(fits, "bytes are full");
    if (fits) {
        out[*length] = big ? high : low;
        out[*length + 1] = big ? low : high;
        *length = (croft_length) (*length + 2);
    }
}

/* Copies forwards, so out may be where bytes is borrowed from. */
void croft_bytes_slice(croft_bytes_view bytes, croft_int start, croft_int end, unsigned char *out, croft_length *length,
                       croft_length capacity)
{
    croft_int index;
    if (start < 0) {
        start = 0;
    }
    if (end > (croft_int) bytes.length) {
        end = bytes.length;
    }
    if (end > start && end - start > (croft_int) capacity) {
        end = start + capacity;
    }
    /* Counted locally, so the loop isn't held back by writing the length
       through a pointer each time. */
    for (index = start; index < end; index++) {
        out[index - start] = bytes.items[index];
    }
    *length = (croft_length) (end > start ? end - start : 0);
}

/* Each byte becomes one character, up to the string's capacity. */
void croft_bytes_to_text(croft_bytes_view bytes, char *out, croft_length *length, croft_length capacity)
{
    croft_length index;
    croft_length count = bytes.length < capacity ? bytes.length : capacity;
    for (index = 0; index < count; index++) {
        out[index] = (char) bytes.items[index];
    }
    *length = count;
    CROFT_CHECK(count == bytes.length, "bytes are longer than a string can hold");
}

void croft_string_to_bytes(croft_string_view text, unsigned char *out, croft_length *length, croft_length capacity)
{
    croft_length index;
    croft_length count = text.length < capacity ? text.length : capacity;
    for (index = 0; index < count; index++) {
        out[index] = (unsigned char) text.text[index];
    }
    *length = count;
    CROFT_CHECK(count == text.length, "text is longer than bytes can hold");
}
