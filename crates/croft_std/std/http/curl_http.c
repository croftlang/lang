/* Std.Http through libcurl, for the CurlHttp adapter. Written out only for
   a target that binds Http to CurlHttp; link the program with -lcurl. */
#include <curl/curl.h>
#include "program.h"
#include "croft_http.h"

/* How many redirects a request follows before it fails with Unreachable. */
#define CROFT_HTTP_REDIRECTS 10

/* How long a request, redirects and all, may take before it fails with
   TimedOut, in milliseconds. */
#define CROFT_HTTP_TIMEOUT 30000L

/* The most characters a URL can have, as the Http port allows. */
#define CROFT_HTTP_URL_LENGTH 1024

/* The most characters a header's name holds, 64, and its value, the
   target's `header_length`, read from the header map's own type. */
#define CROFT_HTTP_NAME_ROOM (sizeof ((croft_http_headers *) 0)->keys[0].text)
#define CROFT_HTTP_VALUE_ROOM (sizeof ((croft_http_headers *) 0)->values[0].text)

/* The methods the Http port sends. */
typedef enum {
    CROFT_HTTP_GET,
    CROFT_HTTP_POST,
    CROFT_HTTP_PUT,
    CROFT_HTTP_DELETE
} croft_http_method;

/* Where libcurl puts the answer's body, sized by the target's
   `body_length`, how much room it has, and whether it ran out of room. */
typedef struct {
    CURL *curl;
    unsigned char *items;
    croft_length *length;
    size_t capacity;
    croft_bool too_large;
} croft_http_answer;

/* How the last request went, for croft_http_failure: 0 when it got a
   response, or else one of the numbers croft_http.h gives. */
static int failure;

/* The URL a response redirects to, when it's a redirect the adapter
   follows: 301, 302, 303, 307 or 308 with a Location. Gives back 0
   otherwise. libcurl owns the text until the next request. */
static char *redirect_target(CURL *curl)
{
    long status = 0;
    char *next = 0;

    curl_easy_getinfo(curl, CURLINFO_RESPONSE_CODE, &status);

    if (status != 301 && status != 302 && status != 303 && status != 307 && status != 308) {
        return 0;
    }

    curl_easy_getinfo(curl, CURLINFO_REDIRECT_URL, &next);

    return next;
}

static size_t collect(char *data, size_t size, size_t count, void *user)
{
    croft_http_answer *answer = (croft_http_answer *) user;
    size_t length = size * count;
    size_t index;

    if (redirect_target(answer->curl) != 0) {
        return length;
    }

    for (index = 0; index < length; index++) {
        if ((size_t) *answer->length >= answer->capacity) {
            answer->too_large = 1;
            return 0;
        }

        answer->items[*answer->length] = (unsigned char) data[index];
        (*answer->length)++;
    }

    return length;
}

/* Whether a header line is a status line, such as "HTTP/1.1 301 Moved",
   which starts each response of a redirect chain. */
static croft_bool starts_response(const char *data, size_t length)
{
    return length >= 5 && data[0] == 'H' && data[1] == 'T' && data[2] == 'T'
        && data[3] == 'P' && data[4] == '/';
}

/* The lower case of an ASCII letter, and any other character as it is. */
static char lower(char c)
{
    return (char) (c >= 'A' && c <= 'Z' ? c - 'A' + 'a' : c);
}

/* Whether the first length characters of name, ignoring case, are the
   known_length characters of known, which is in lower case. */
static croft_bool same_name(const char *known, size_t known_length, const char *name, size_t length)
{
    size_t index = 0;

    if (known_length != length) {
        return 0;
    }

    while (index < length && known[index] == lower(name[index])) {
        index++;
    }

    return index == length;
}

/* Where headers already keeps the header named by the first length
   characters of name, ignoring case, or headers->length when it doesn't. */
static croft_length find_header(const croft_http_headers *headers, const char *name, size_t length)
{
    croft_length entry;

    for (entry = 0; entry < headers->length; entry++) {
        if (same_name(headers->keys[entry].text, headers->keys[entry].length, name, length)) {
            return entry;
        }
    }

    return headers->length;
}

/* Each header line, "Name: value", kept with its name in lower case. A new
   status line starts the headers again, so only the last response's are kept.
   A header that comes more than once is kept once, its values joined with
   ", " in the order they came, as fetch's Headers.get gives them. A header
   whose name is longer than 64 characters or whose value is longer than
   the target's `header_length` is left out, rather than kept cut short,
   and so is a repeated value that won't fit beside the ones before it.
   Each set-cookie value is also kept on its own in cookies, in the order
   they came, as fetch's Headers.getSetCookie gives them, up to as many as
   cookies holds, leaving out one longer than a string. */
static size_t keep_header(char *data, size_t size, size_t count, void *user)
{
    std_http_Response *out = (std_http_Response *) user;
    croft_http_headers *headers;
    croft_string *cookie;
    size_t length = size * count;
    size_t colon = 0;
    size_t start;
    size_t end;
    size_t index;
    croft_length at;

    if (starts_response(data, length)) {
        croft_clear(&out->headers, sizeof out->headers);
        croft_clear(&out->cookies, sizeof out->cookies);

        return length;
    }

    headers = &out->headers;

    while (colon < length && data[colon] != ':') {
        colon++;
    }

    if (colon == length) {
        return length;
    }

    start = colon + 1;

    while (start < length && data[start] == ' ') {
        start++;
    }

    end = start;

    while (end < length && data[end] != '\r' && data[end] != '\n') {
        end++;
    }

    if (same_name("set-cookie", 10, data, colon) && end - start <= CROFT_STRING_CAPACITY
        && (size_t) out->cookies.length < sizeof out->cookies.items / sizeof out->cookies.items[0]) {
        cookie = &out->cookies.items[out->cookies.length];

        for (index = start; index < end; index++) {
            cookie->text[index - start] = data[index];
        }

        cookie->length = (croft_length) (end - start);
        out->cookies.length++;
    }

    if (colon > CROFT_HTTP_NAME_ROOM || end - start > CROFT_HTTP_VALUE_ROOM) {
        return length;
    }

    at = find_header(headers, data, colon);

    if (at < headers->length) {
        if (headers->values[at].length + 2 + (end - start) > CROFT_HTTP_VALUE_ROOM) {
            return length;
        }

        headers->values[at].text[headers->values[at].length++] = ',';
        headers->values[at].text[headers->values[at].length++] = ' ';

        for (index = start; index < end; index++) {
            headers->values[at].text[headers->values[at].length++] = data[index];
        }

        return length;
    }

    if ((size_t) at >= sizeof headers->keys / sizeof headers->keys[0]) {
        return length;
    }

    for (index = 0; index < colon; index++) {
        headers->keys[at].text[index] = lower(data[index]);
    }

    headers->keys[at].length = (croft_length) colon;

    for (index = start; index < end; index++) {
        headers->values[at].text[index - start] = data[index];
    }

    headers->values[at].length = (croft_length) (end - start);
    headers->length++;

    return length;
}

/* Whether text holds a carriage return, a line feed or a NUL, any of
   which would end a header line early and could slip another header, or a
   whole request, in after it. */
static croft_bool breaks_line(const char *text, croft_length length)
{
    croft_length index;

    for (index = 0; index < length; index++) {
        char c = text[index];

        if (c == '\r' || c == '\n' || c == '\0') {
            return 1;
        }
    }

    return 0;
}

/* Whether a header's name is one libcurl sends as it is: not empty, with
   no colon to end it early, and nothing that breaks the line. */
static croft_bool is_header_name(const char *name, croft_length length)
{
    croft_length index;

    if (length == 0 || breaks_line(name, length)) {
        return 0;
    }

    for (index = 0; index < length; index++) {
        if (name[index] == ':') {
            return 0;
        }
    }

    return 1;
}

/* Each header as a line for libcurl, "Name: value", added to *list. A
   header with an empty value is written "Name;", since libcurl takes
   "Name:" to mean the header should not be sent at all. Gives back 0 when
   a header is unsafe to send or libcurl has no room for it; the caller
   frees whatever lines were added. */
static croft_bool add_headers(const croft_http_headers *headers, struct curl_slist **list)
{
    char line[CROFT_HTTP_NAME_ROOM + CROFT_HTTP_VALUE_ROOM + 3];

    struct curl_slist *grown;

    croft_length entry;
    croft_length index;
    size_t at;

    for (entry = 0; entry < headers->length; entry++) {
        const char *name = headers->keys[entry].text;
        croft_length name_length = headers->keys[entry].length;
        const char *value = headers->values[entry].text;
        croft_length value_length = headers->values[entry].length;

        if (!is_header_name(name, name_length) || breaks_line(value, value_length)) {
            return 0;
        }

        at = 0;

        for (index = 0; index < name_length; index++) {
            line[at++] = name[index];
        }

        if (value_length == 0) {
            line[at++] = ';';
        } else {
            line[at++] = ':';
            line[at++] = ' ';
        }

        for (index = 0; index < value_length; index++) {
            line[at++] = value[index];
        }

        line[at] = '\0';

        grown = curl_slist_append(*list, line);

        if (grown == 0) {
            return 0;
        }

        *list = grown;
    }

    return 1;
}

/* Copies url, length characters, into address, ending it with a NUL.
   Gives back 0 for a URL longer than the port allows or with a NUL in it,
   which would otherwise reach libcurl cut short. */
static croft_bool copy_url(const unsigned char *url, long length, char *address)
{
    long index;

    if (length > CROFT_HTTP_URL_LENGTH) {
        return 0;
    }

    for (index = 0; index < length; index++) {
        if (url[index] == '\0') {
            return 0;
        }

        address[index] = (char) url[index];
    }

    address[index] = '\0';

    return 1;
}

/* Copies a URL libcurl gave back into address, ending it with a NUL.
   Gives back 0 for a URL longer than the port allows. */
static croft_bool copy_address(const char *url, char *address)
{
    size_t index;

    for (index = 0; url[index] != '\0'; index++) {
        if (index == CROFT_HTTP_URL_LENGTH) {
            return 0;
        }

        address[index] = url[index];
    }

    address[index] = '\0';

    return 1;
}

/* Whether one part of two parsed URLs is the same, ignoring case. A part
   that's missing from either counts as different. */
static croft_bool same_part(CURLU *first, CURLU *second, CURLUPart part, unsigned int flags)
{
    char *one = 0;
    char *two = 0;
    croft_bool same = 0;
    size_t index;

    if (curl_url_get(first, part, &one, flags) == CURLUE_OK
        && curl_url_get(second, part, &two, flags) == CURLUE_OK) {
        for (index = 0; one[index] != '\0' && two[index] != '\0'; index++) {
            char a = one[index];
            char b = two[index];

            if ((a >= 'A' && a <= 'Z' ? a - 'A' + 'a' : a) != (b >= 'A' && b <= 'Z' ? b - 'A' + 'a' : b)) {
                break;
            }
        }

        same = one[index] == '\0' && two[index] == '\0';
    }

    curl_free(one);
    curl_free(two);

    return same;
}

/* Whether two URLs have the same origin: the same scheme, host and port,
   with the scheme's own port when none is written. Two URLs libcurl can't
   read count as different origins. */
static croft_bool same_origin(const char *from, const char *to)
{
    CURLU *first = curl_url();
    CURLU *second = curl_url();
    croft_bool same = 0;

    if (first != 0 && second != 0 && curl_url_set(first, CURLUPART_URL, from, 0) == CURLUE_OK
        && curl_url_set(second, CURLUPART_URL, to, 0) == CURLUE_OK) {
        same = same_part(first, second, CURLUPART_SCHEME, 0) && same_part(first, second, CURLUPART_HOST, 0)
            && same_part(first, second, CURLUPART_PORT, CURLU_DEFAULT_PORT);
    }

    curl_url_cleanup(first);
    curl_url_cleanup(second);

    return same;
}

/* The method a redirect with that status asks for next: 303 turns any
   method into GET, 301 and 302 turn POST into GET, and the rest keep it. */
static croft_http_method redirected(croft_http_method method, long status)
{
    if (status == 303 || ((status == 301 || status == 302) && method == CROFT_HTTP_POST)) {
        return CROFT_HTTP_GET;
    }

    return method;
}

/* Sets the URL, the method and, for POST and PUT, the body for the next
   request on curl. */
static void aim(CURL *curl, const char *address, croft_http_method method, const unsigned char *body,
                long length)
{
    curl_easy_setopt(curl, CURLOPT_URL, address);
    curl_easy_setopt(curl, CURLOPT_HTTPGET, 1L);
    curl_easy_setopt(curl, CURLOPT_CUSTOMREQUEST, (char *) 0);

    if (method == CROFT_HTTP_DELETE) {
        curl_easy_setopt(curl, CURLOPT_CUSTOMREQUEST, "DELETE");
    }

    if (method != CROFT_HTTP_POST && method != CROFT_HTTP_PUT) {
        return;
    }

    curl_easy_setopt(curl, CURLOPT_POST, 1L);
    curl_easy_setopt(curl, CURLOPT_POSTFIELDS, (const char *) body);
    curl_easy_setopt(curl, CURLOPT_POSTFIELDSIZE, length);

    if (method == CROFT_HTTP_PUT) {
        curl_easy_setopt(curl, CURLOPT_CUSTOMREQUEST, "PUT");
    }
}

/* Sends a request and follows its redirects here rather than in libcurl,
   which would keep PUT and DELETE through a 303 and send the program's
   headers to whatever host a redirect names. A redirect to another origin
   drops every header the program set, for the rest of the chain. */
static void request(croft_http_method method, const unsigned char *url, long url_length,
                    const croft_http_headers *headers, const unsigned char *body, long length,
                    std_http_Response *out)
{
    char address[CROFT_HTTP_URL_LENGTH + 1];
    croft_http_answer answer;

    struct curl_slist *lines = 0;

    CURL *curl;
    CURLcode code;
    char *next;
    double spent = 0;
    long left = CROFT_HTTP_TIMEOUT;
    long status = 0;
    int redirects = 0;
    croft_bool keep_headers = 1;

    croft_clear(out, sizeof (*out));
    failure = 0;

    if (!copy_url(url, url_length, address) || !add_headers(headers, &lines)) {
        curl_slist_free_all(lines);

        failure = CROFT_HTTP_UNREACHABLE;

        return;
    }

    curl = curl_easy_init();

    if (curl == 0) {
        curl_slist_free_all(lines);
        failure = CROFT_HTTP_UNREACHABLE;

        return;
    }

    answer.curl = curl;
    answer.items = out->body.items;
    answer.length = &out->body.length;
    answer.capacity = sizeof (out->body.items);
    answer.too_large = 0;

#if LIBCURL_VERSION_NUM >= 0x075500
    curl_easy_setopt(curl, CURLOPT_PROTOCOLS_STR, "http,https");
#else
    curl_easy_setopt(curl, CURLOPT_PROTOCOLS, (long) (CURLPROTO_HTTP | CURLPROTO_HTTPS));
#endif
    curl_easy_setopt(curl, CURLOPT_WRITEFUNCTION, collect);
    curl_easy_setopt(curl, CURLOPT_WRITEDATA, &answer);
    curl_easy_setopt(curl, CURLOPT_HEADERFUNCTION, keep_header);
    curl_easy_setopt(curl, CURLOPT_HEADERDATA, out);

    for (;;) {
        aim(curl, address, method, body, length);
        curl_easy_setopt(curl, CURLOPT_HTTPHEADER, keep_headers ? lines : (struct curl_slist *) 0);
        curl_easy_setopt(curl, CURLOPT_TIMEOUT_MS, left);

        code = curl_easy_perform(curl);

        if (code != CURLE_OK) {
            break;
        }

        next = redirect_target(curl);

        if (next == 0) {
            break;
        }

        curl_easy_getinfo(curl, CURLINFO_TOTAL_TIME, &spent);
        curl_easy_getinfo(curl, CURLINFO_RESPONSE_CODE, &status);
        left -= (long) (spent * 1000);

        if (left <= 0) {
            code = CURLE_OPERATION_TIMEDOUT;

            break;
        }

        if (redirects == CROFT_HTTP_REDIRECTS) {
            code = CURLE_TOO_MANY_REDIRECTS;

            break;
        }

        if (!same_origin(address, next)) {
            keep_headers = 0;
        }

        if (!copy_address(next, address)) {
            code = CURLE_URL_MALFORMAT;

            break;
        }

        method = redirected(method, status);
        redirects++;
    }

    curl_easy_getinfo(curl, CURLINFO_RESPONSE_CODE, &status);
    curl_easy_cleanup(curl);
    curl_slist_free_all(lines);

    if (answer.too_large) {
        croft_clear(out, sizeof (*out));
        failure = CROFT_HTTP_TOO_LARGE;
    } else if (code == CURLE_OPERATION_TIMEDOUT) {
        failure = CROFT_HTTP_TIMED_OUT;
    } else if (code != CURLE_OK) {
        croft_clear(out, sizeof (*out));
        failure = CROFT_HTTP_UNREACHABLE;
    } else {
        out->status = status;
#ifdef CROFT_INDEX_croft_http_headers
        /* A program with large header maps keeps a hash index beside the
           entries, which keep_header filled without it. */
        CROFT_INDEX_croft_http_headers(&out->headers);
#endif
    }
}

int croft_http_failure(void)
{
    return failure;
}

void croft_http_get(const unsigned char *url, long url_length, const croft_http_headers *headers,
                    std_http_Response *out)
{
    request(CROFT_HTTP_GET, url, url_length, headers, 0, 0, out);
}

void croft_http_post(const unsigned char *url, long url_length, const croft_http_headers *headers,
                     const unsigned char *body, long length, std_http_Response *out)
{
    request(CROFT_HTTP_POST, url, url_length, headers, body, length, out);
}

void croft_http_put(const unsigned char *url, long url_length, const croft_http_headers *headers,
                    const unsigned char *body, long length, std_http_Response *out)
{
    request(CROFT_HTTP_PUT, url, url_length, headers, body, length, out);
}

void croft_http_delete(const unsigned char *url, long url_length, const croft_http_headers *headers,
                       std_http_Response *out)
{
    request(CROFT_HTTP_DELETE, url, url_length, headers, 0, 0, out);
}
