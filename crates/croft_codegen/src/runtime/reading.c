
/* Reading one character of a string or one byte of Bytes. This is written
   into the program's own C file, not the runtime's, so the C compiler can
   inline it where it's called: a loop such as `text.code_at(i)` over a long
   text then reads each character in place rather than calling a function
   for it. An 8-bit build still has it once. */

/* The code of the character at index, from 0 to 255, or 0 when there is no
   character there. */
croft_bool croft_string_code_at(croft_string_view text, croft_int index, croft_int *out)
{
    if (index < 0 || index >= (croft_int) text.length) {
        return 0;
    }
    *out = (croft_int) (unsigned char) text.text[index];
    return 1;
}

/* The byte at index, from 0 to 255, or 0 when there is no byte there. */
croft_bool croft_bytes_get(croft_bytes_view bytes, croft_int index, croft_int *out)
{
    if (index < 0 || index >= (croft_int) bytes.length) {
        *out = 0;
        return 0;
    }
    *out = bytes.items[index];
    return 1;
}
