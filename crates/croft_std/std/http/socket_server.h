/* The natives std.socket_server's adapters call. Those that wait on a
   socket give up a task's turn while they do, and the task makes the call
   again on a later turn. */
#ifndef CROFT_SERVER_H
#define CROFT_SERVER_H
#include "program.h"

/* Why the server couldn't listen: each is one of std.http's errors. */
#define CROFT_SERVER_PORT_IN_USE 1
#define CROFT_SERVER_CANT_LISTEN 2

/* Why a file couldn't be sent. */
#define CROFT_SERVER_NO_FILE 1
#define CROFT_SERVER_NOT_A_FILE 2

/* 0 when it listens on the port, or else why it can't. */
int croft_server_listen(long port_number);
/* The next connection's id, or -1 when there's none. */
long croft_server_accept(void);
/* The next request on the connection, into `out`. */
void croft_server_read(const std_http_Connection *connection, std_http_Request *out);
/* Whether the last croft_server_read filled its request: 0 when the
   connection closed, or the call gave up its task's turn. */
int croft_server_read_some(void);
void croft_server_respond(const std_http_Request *request, const std_http_Response *response);
void croft_server_begin(const std_http_Request *request, const std_http_Response *response, long length);
void croft_server_send(const std_http_Request *request, const unsigned char *part, long length);
/* 0 when the file was sent, or else why it wasn't. */
int croft_server_send_file(const std_http_Request *request, const std_http_Response *response,
    const unsigned char *path, long path_length);

#endif
