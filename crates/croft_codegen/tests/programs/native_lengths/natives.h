/* The natives the pages' adapters call, in plain C. */
#ifndef PAGES_NATIVES_H
#define PAGES_NATIVES_H

const char *long_text(void);
long long_bytes(unsigned char *out, long room);
int ended(void);

#endif
