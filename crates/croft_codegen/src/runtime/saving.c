
/* Writing and reading saved values, for repositories kept through Storage.
   A number is four bytes, least significant first; a length is two. Each
   gives back 0 when the bytes are full, or have run out. A save is written
   through a croft_bytes_writer, so it goes into Bytes of any size, and read
   back from a croft_bytes_view. A writer's length never passes its capacity,
   and a reader's place never passes the end, so the room left is found by
   taking one from the other: adding to the length or the place instead
   could wrap on a 16-bit int.

   The writer is filled in through a pointer rather than given back: it
   takes six bytes on an 8-bit machine, and cc65 can't give back a struct
   of that size. */

void croft_bytes_writer_to(unsigned char *items, croft_length *length, croft_length capacity, croft_bytes_writer *out)
{
    out->items = items;
    out->length = length;
    out->capacity = capacity;
    *length = 0;
}

croft_bool croft_bytes_put_int(croft_bytes_writer *out, croft_int value)
{
    unsigned long bits = (unsigned long) value;
    int index;
    if (out->capacity - *out->length < 4) {
        return 0;
    }
    for (index = 0; index < 4; index++) {
        out->items[*out->length] = (unsigned char) (bits & 0xFFUL);
        (*out->length)++;
        bits >>= 8;
    }
    return 1;
}

croft_bool croft_bytes_take_int(croft_bytes_view in, croft_length *at, croft_int *out)
{
    unsigned long bits = 0;
    int index;
    if (in.length - *at < 4) {
        return 0;
    }
    for (index = 3; index >= 0; index--) {
        bits = (bits << 8) | in.items[*at + index];
    }
    *at = (croft_length) (*at + 4);
    /* Back from unsigned without relying on the compiler to wrap. */
    *out = bits > 0x7FFFFFFFUL ? -(croft_int) (0xFFFFFFFFUL - bits) - 1 : (croft_int) bits;
    return 1;
}

croft_bool croft_bytes_put_byte(croft_bytes_writer *out, croft_u8 value)
{
    if (out->capacity - *out->length < 1) {
        return 0;
    }
    out->items[*out->length] = value;
    (*out->length)++;
    return 1;
}

croft_bool croft_bytes_take_byte(croft_bytes_view in, croft_length *at, croft_u8 *out)
{
    if (in.length - *at < 1) {
        return 0;
    }
    *out = in.items[*at];
    *at = (croft_length) (*at + 1);
    return 1;
}

croft_bool croft_bytes_put_length(croft_bytes_writer *out, croft_length length)
{
    if (out->capacity - *out->length < 2) {
        return 0;
    }
    out->items[*out->length] = (unsigned char) (length & 0xFF);
    out->items[*out->length + 1] = (unsigned char) (length >> 8);
    *out->length = (croft_length) (*out->length + 2);
    return 1;
}

/* The two bytes are read through a pointer: zsdcc, z88dk's compiler, makes
   this more than twice as long when it indexes in.items after the check. */
croft_bool croft_bytes_take_length(croft_bytes_view in, croft_length *at, croft_length *out)
{
    const unsigned char *place = in.items + *at;
    if (in.length - *at < 2) {
        return 0;
    }
    *out = (croft_length) (place[0] | (place[1] << 8));
    *at = (croft_length) (*at + 2);
    return 1;
}

croft_bool croft_bytes_put_string(croft_bytes_writer *out, croft_string_view text)
{
    croft_length index;
    if (!croft_bytes_put_length(out, text.length) || text.length > out->capacity - *out->length) {
        return 0;
    }
    for (index = 0; index < text.length; index++) {
        out->items[*out->length] = (unsigned char) text.text[index];
        (*out->length)++;
    }
    return 1;
}

/* Fails when the saved text is longer than there is room for. */
croft_bool croft_bytes_take_string(croft_bytes_view in, croft_length *at, char *text, croft_length *length,
                                   croft_length capacity)
{
    croft_length index;
    if (!croft_bytes_take_length(in, at, length) || *length > capacity || *length > in.length - *at) {
        return 0;
    }
    for (index = 0; index < *length; index++) {
        text[index] = (char) in.items[*at + index];
    }
    *at = (croft_length) (*at + *length);
    return 1;
}

croft_bool croft_bytes_put_bytes(croft_bytes_writer *out, croft_bytes_view bytes)
{
    croft_length index;
    if (!croft_bytes_put_length(out, bytes.length) || bytes.length > out->capacity - *out->length) {
        return 0;
    }
    for (index = 0; index < bytes.length; index++) {
        out->items[*out->length] = bytes.items[index];
        (*out->length)++;
    }
    return 1;
}

croft_bool croft_bytes_take_bytes(croft_bytes_view in, croft_length *at, unsigned char *items, croft_length *length,
                                  croft_length capacity)
{
    croft_length index;
    if (!croft_bytes_take_length(in, at, length) || *length > capacity || *length > in.length - *at) {
        return 0;
    }
    for (index = 0; index < *length; index++) {
        items[index] = in.items[*at + index];
    }
    *at = (croft_length) (*at + *length);
    return 1;
}

/* The key an aggregate is kept under: the repository's prefix and its
   identity, short enough for the 8.3 names of FAT disks. A key that's
   longer stops the program with too_long: cut short, it could be another
   aggregate's key, and saving would overwrite that aggregate. */
void croft_storage_key(const char *prefix, croft_int identity, const char *too_long, croft_string *out)
{
    croft_string number;
    croft_length length = 0;
    croft_int_to_string(identity, CROFT_OUT(number));
    while (prefix[length] != '\0') {
        length++;
    }
    if (length + number.length > CROFT_KEY_LENGTH) {
        croft_fail(too_long);
    }
    croft_string_set(prefix, CROFT_OUT(*out));
    croft_string_join(CROFT_VIEW(*out), CROFT_VIEW(number), CROFT_OUT(*out));
}
