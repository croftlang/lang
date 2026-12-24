/* The natives the adapters call. cc65 passes the last argument in A, X
 * and `sreg` with `__fastcall__`, and z88dk's zsdcc passes it in DEHL with
 * `__z88dk_fastcall`, and each gives a `long` back the same way. */
#ifndef SEVENS_NATIVES_H
#define SEVENS_NATIVES_H

#if defined(__CC65__)
long __fastcall__ add_seven(long n);
#elif defined(__SDCC)
long add_seven(long n) __z88dk_fastcall;
#else
long add_seven(long n);
#endif

void silence(void);

#endif
