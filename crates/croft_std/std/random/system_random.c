/* std.random through the operating system's own random numbers, for the
   std.system_random adapters: arc4random_buf on macOS and the BSDs,
   getrandom on Linux, random_get on WASI, and the file /dev/urandom
   anywhere else, or where getrandom isn't there. A build that defines CROFT_RANDOM_FILE reads
   that file instead, on every machine. With nothing to read, the program
   stops, since it has no number to give. croft_random_between, which both
   of Std.Random's adapters share, is in between.c, written after this. */
#if !defined(CROFT_RANDOM_FILE)
#if defined(__APPLE__) || defined(__FreeBSD__) || defined(__OpenBSD__) || defined(__NetBSD__) || defined(__DragonFly__)
#define CROFT_RANDOM_ARC4
#elif defined(__wasi__)
#define CROFT_RANDOM_WASI
#elif defined(__linux__)
#include <features.h>
#if defined(__GLIBC__) && (__GLIBC__ > 2 || (__GLIBC__ == 2 && __GLIBC_MINOR__ >= 25))
#define CROFT_RANDOM_GETRANDOM
#endif
#endif
#define CROFT_RANDOM_FILE "/dev/urandom"
#endif

#if !defined(CROFT_RANDOM_ARC4) && !defined(CROFT_RANDOM_WASI)
#define CROFT_RANDOM_READS_FILE
#endif

#include <stdio.h>
#include "program.h"
#include "croft_random.h"

#ifdef CROFT_RANDOM_ARC4
#include <stddef.h>

/* Declared here, since some systems' stdlib.h hides it under -std=c89. */
void arc4random_buf(void *buffer, size_t length);
#endif

#ifdef CROFT_RANDOM_WASI
/* WASI's own call, which fills a buffer and gives 0 when it could. */
__attribute__((import_module("wasi_snapshot_preview1"), import_name("random_get")))
int croft_wasi_random_get(void *buffer, unsigned long length);
#endif

#ifdef CROFT_RANDOM_GETRANDOM
#include <errno.h>
#include <sys/random.h>
#endif

/* Keeps a number to its lowest 32 bits, where an unsigned long has more. */
#define CROFT_RANDOM_BITS 0xFFFFFFFFUL

#ifndef CROFT_RANDOM_ARC4
/* What the program says when it stops for want of random numbers. */
static const char croft_random_unread[] =
    "between: can't read random numbers from the system";
#endif

#ifdef CROFT_RANDOM_READS_FILE
/* The file random numbers are read from, opened once and kept open. */
static FILE *croft_random_file = 0;

/* Fills `bytes` from the file, or stops the program when it can't. */
static void croft_random_from_file(unsigned char *bytes, unsigned int count)
{
    if (croft_random_file == 0) {
        croft_random_file = fopen(CROFT_RANDOM_FILE, "rb");
    }

    if (croft_random_file == 0 || fread(bytes, 1, count, croft_random_file) != count) {
        croft_fail(croft_random_unread);
    }
}
#endif

/* Fills `bytes` with random ones from the operating system. */
static void croft_random_fill(unsigned char *bytes, unsigned int count)
{
#if defined(CROFT_RANDOM_ARC4)
    arc4random_buf(bytes, count);
#elif defined(CROFT_RANDOM_WASI)
    if (croft_wasi_random_get(bytes, count) != 0) {
        croft_fail(croft_random_unread);
    }
#elif defined(CROFT_RANDOM_GETRANDOM)
    unsigned int filled = 0;
    long got;

    while (filled < count) {
        got = (long) getrandom(bytes + filled, count - filled, 0);

        if (got > 0) {
            filled += (unsigned int) got;

            continue;
        }

        if (got < 0 && errno == EINTR) {
            continue;
        }

        /* A kernel older than getrandom: read the file instead. */
        croft_random_from_file(bytes, count);

        return;
    }
#else
    croft_random_from_file(bytes, count);
#endif
}

/* The next 32 random bits. */
static unsigned long croft_random_next(void)
{
    unsigned char bytes[4];

    croft_random_fill(bytes, 4);

    return (unsigned long) bytes[0]
        | ((unsigned long) bytes[1] << 8)
        | ((unsigned long) bytes[2] << 16)
        | ((unsigned long) bytes[3] << 24);
}
