
/* Clearing values. This is written into the program's own C file, not the
   runtime's, so the C compiler can inline it where it's called. A value is
   cleared before every Option a loop makes, as in `list.get(i).unwrap_or(0)`,
   and once it's inlined the compiler sees what size it clears and drops
   what's set again straight after. An 8-bit build still has it once. */

/* Sets every byte of a value to zero, so unused parts are never read unset. */
void croft_clear(void *value, unsigned int size)
{
    unsigned char *bytes = (unsigned char *) value;
    unsigned int index;
    for (index = 0; index < size; index++) {
        bytes[index] = 0;
    }
}
