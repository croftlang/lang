/* The natives std.curl_http's adapters call. A URL comes as its
   characters and how many there are, since a Croft string may hold a NUL,
   which would end a C string early. Each native fills `out` with the
   response, and croft_http_failure then gives back how the request went. */
#ifndef CROFT_HTTP_H
#define CROFT_HTTP_H
#include "program.h"

/* What went wrong: each is one of std.http's errors. */
#define CROFT_HTTP_UNREACHABLE 1
#define CROFT_HTTP_TIMED_OUT 2
#define CROFT_HTTP_TOO_LARGE 3

/* How the last request went: 0 when it got a response, or else one of the
   numbers above. */
int croft_http_failure(void);

void croft_http_get(const unsigned char *url, long url_length, const croft_http_headers *headers,
    std_http_Response *out);
void croft_http_post(const unsigned char *url, long url_length, const croft_http_headers *headers,
    const unsigned char *body, long length, std_http_Response *out);
void croft_http_put(const unsigned char *url, long url_length, const croft_http_headers *headers,
    const unsigned char *body, long length, std_http_Response *out);
void croft_http_delete(const unsigned char *url, long url_length, const croft_http_headers *headers,
    std_http_Response *out);

#endif
