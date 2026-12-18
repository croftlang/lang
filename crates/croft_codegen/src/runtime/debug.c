
/* What `debug` writes out: a value as it would be written in Croft, on the
   error output. A value made of parts, such as a record or a list, goes on
   one line when it fits in CROFT_DEBUG_WIDTH characters, and puts each part
   on a line of its own when it doesn't. */

/* Writes count characters of text, or, while only measuring, counts them.
   Each is written with fputc: z88dk's fwrite writes nothing to stderr. The
   room left on the line is compared with count, as adding count to the
   column could wrap on a 16-bit int. */
void croft_debug_chars(croft_debug *debug, const char *text, croft_length count)
{
    croft_length index;
    if (debug->column > CROFT_DEBUG_WIDTH || count > CROFT_DEBUG_WIDTH - debug->column) {
        debug->too_long = 1;
        debug->column = CROFT_DEBUG_WIDTH + 1;
    } else {
        debug->column = (croft_u16) (debug->column + count);
    }
    if (!debug->measuring) {
        for (index = 0; index < count; index++) {
            fputc(text[index], stderr);
        }
    }
}

/* Writes text that ends with a zero. */
void croft_debug_text(croft_debug *debug, const char *text)
{
    croft_length count = 0;
    while (text[count] != '\0') {
        count++;
    }
    croft_debug_chars(debug, text, count);
}

/* Starts a new line, indented to how deep the parts being written are. */
void croft_debug_new_line(croft_debug *debug)
{
    croft_u16 space;
    if (!debug->measuring) {
        fputc('\n', stderr);
    }
    debug->column = 0;
    for (space = 0; space < debug->depth; space++) {
        croft_debug_chars(debug, "    ", 4);
    }
}

/* Starts a value made of count parts by writing open, such as `[` or
   `Dose {`, and gives back how its parts are laid out: on the line of a
   value around it that fits (CROFT_DEBUG_FLAT), on one line because the
   whole value fits (CROFT_DEBUG_FITS), or each on a line of its own
   (CROFT_DEBUG_BROKEN). To know whether it fits, write measures the value
   first without writing anything. */
croft_u8 croft_debug_open(croft_debug *debug, const char *open, croft_debug_writer write, const void *value, croft_length count)
{
    croft_debug trial;
    croft_u8 layout = CROFT_DEBUG_FLAT;
    if (!debug->flat && count > 0) {
        trial = *debug;
        trial.measuring = 1;
        trial.flat = 1;
        trial.too_long = 0;
        write(value, &trial);
        layout = trial.too_long ? CROFT_DEBUG_BROKEN : CROFT_DEBUG_FITS;
    }
    croft_debug_text(debug, open);
    if (layout == CROFT_DEBUG_FITS) {
        debug->flat = 1;
    }
    if (layout == CROFT_DEBUG_BROKEN) {
        debug->depth++;
    }
    return layout;
}

/* Goes on to part index of a value opened with croft_debug_open. Parts on
   one line are kept apart by `, `; on lines of their own, a list's are
   ended with `,` and a record's fields with nothing. A record's braces have
   a space inside them. */
void croft_debug_part(croft_debug *debug, croft_u8 layout, croft_length index, croft_bool record)
{
    if (layout == CROFT_DEBUG_BROKEN) {
        if (index > 0 && !record) {
            croft_debug_chars(debug, ",", 1);
        }
        croft_debug_new_line(debug);
        return;
    }
    if (index > 0) {
        croft_debug_chars(debug, ", ", 2);
    } else if (record) {
        croft_debug_chars(debug, " ", 1);
    }
}

/* Ends a value opened with croft_debug_open by writing close. */
void croft_debug_close(croft_debug *debug, croft_u8 layout, const char *close, croft_bool record)
{
    if (layout == CROFT_DEBUG_BROKEN) {
        debug->depth--;
        croft_debug_new_line(debug);
    } else if (record) {
        croft_debug_chars(debug, " ", 1);
    }
    if (layout == CROFT_DEBUG_FITS) {
        debug->flat = 0;
    }
    croft_debug_text(debug, close);
}

/* Writes a whole number. */
void croft_debug_int(croft_int value, croft_debug *debug)
{
    char digits[12];
    croft_length length;
    croft_int_to_string(value, digits, &length, (croft_length) sizeof (digits));
    croft_debug_chars(debug, digits, length);
}

/* Writes a Decimal<places> kept as a whole number of its smallest unit. */
void croft_debug_decimal(croft_int value, croft_int places, croft_debug *debug)
{
    char digits[24];
    croft_length length;
    croft_decimal_to_string(value, places, digits, &length, (croft_length) sizeof (digits));
    croft_debug_chars(debug, digits, length);
}

/* Writes a Float. */
void croft_debug_float(double value, croft_debug *debug)
{
    char digits[32];
    sprintf(digits, "%g", value);
    croft_debug_text(debug, digits);
}

/* Writes `true` or `false`. */
void croft_debug_bool(croft_bool value, croft_debug *debug)
{
    croft_debug_text(debug, value ? "true" : "false");
}

/* Writes a string in quotes, with `"`, `\` and line breaks escaped as they
   would be in Croft. */
void croft_debug_string(croft_string_view text, croft_debug *debug)
{
    croft_length index;
    croft_debug_chars(debug, "\"", 1);
    for (index = 0; index < text.length; index++) {
        switch (text.text[index]) {
        case '"':
            croft_debug_chars(debug, "\\\"", 2);
            break;
        case '\\':
            croft_debug_chars(debug, "\\\\", 2);
            break;
        case '\n':
            croft_debug_chars(debug, "\\n", 2);
            break;
        case '\r':
            croft_debug_chars(debug, "\\r", 2);
            break;
        case '\t':
            croft_debug_chars(debug, "\\t", 2);
            break;
        default:
            croft_debug_chars(debug, text.text + index, 1);
        }
    }
    croft_debug_chars(debug, "\"", 1);
}

/* Writes the values of Bytes, a croft_bytes_view, as a list in hex. */
void croft_debug_bytes_values(const void *value, croft_debug *debug)
{
    const croft_bytes_view *bytes = (const croft_bytes_view *) value;
    const char *digits = "0123456789ABCDEF";
    char hex[4];
    croft_length index;
    croft_u8 layout = croft_debug_open(debug, "[", croft_debug_bytes_values, value, bytes->length);
    hex[0] = '0';
    hex[1] = 'x';
    for (index = 0; index < bytes->length && CROFT_DEBUG_GOING(debug); index++) {
        croft_debug_part(debug, layout, index, 0);
        hex[2] = digits[bytes->items[index] >> 4];
        hex[3] = digits[bytes->items[index] & 15];
        croft_debug_chars(debug, hex, 4);
    }
    croft_debug_close(debug, layout, "]", 0);
}

/* Writes Bytes as Croft writes them: `[0x44, 0x4E]`. */
void croft_debug_bytes(croft_bytes_view bytes, croft_debug *debug)
{
    croft_debug_bytes_values(&bytes, debug);
}

/* Where the value `debug` is writing has got to. */
croft_debug croft_debug_state;

/* Starts writing a value for `debug`, after where, which names the file,
   line and expression. What the program has printed so far is written
   first, so the two outputs stay in order. */
void croft_debug_start(const char *where)
{
    fflush(stdout);
    croft_debug_state.column = 0;
    croft_debug_state.depth = 0;
    croft_debug_state.measuring = 0;
    croft_debug_state.flat = 0;
    croft_debug_state.too_long = 0;
    croft_debug_text(&croft_debug_state, where);
}

/* Ends the line a value for `debug` was written on. */
void croft_debug_end(void)
{
    fputc('\n', stderr);
}

/* Stops the program after `debug_stop` has written its value. */
void croft_debug_stop(void)
{
    exit(1);
}
