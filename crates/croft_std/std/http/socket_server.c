/* Std.Http's Server through POSIX sockets, for the SocketServer adapter.

   Each connection keeps what it has read so far and how much of its answer
   it has sent, because a task that gives up its turn calls the native
   again from the start on a later one. With a scheduler, sockets don't
   block: a call that has to wait asks the scheduler, which lets the other
   tasks run until the socket is ready or its deadline passes. Without one,
   the call waits on its own. */
#if defined(__linux__) && !defined(_POSIX_C_SOURCE)
#define _POSIX_C_SOURCE 200112L
#endif

#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <sys/types.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/uio.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <poll.h>
#include <unistd.h>
#include "program.h"
#include "croft_server.h"

/* A server in several processes on Linux opens the port in each with
   SO_REUSEPORT, and has each stop when the first does. glibc hides
   SO_REUSEPORT from a strict C89 build, so it comes from the kernel's own
   header, which has the right value for each kind of machine. */
#if defined(CROFT_SERVER_PROCESSES) && defined(__linux__)
#ifndef SO_REUSEPORT
#include <asm/socket.h>
#endif
#define CROFT_SHARES_PORT
#include <sys/prctl.h>
#endif

#ifdef CROFT_SERVER_PROCESSES
#include <stdlib.h>
#include <sys/wait.h>
#endif

/* The machine's sendfile, which sends a file to a socket without its bytes
   passing through the program: Linux's or macOS's. Other machines read the
   file in parts and send each. */
#if defined(__linux__)
#include <sys/sendfile.h>
#define CROFT_LINUX_SENDFILE
#elif defined(__APPLE__)
#define CROFT_MACOS_SENDFILE
#endif

/* How long a client gets, in milliseconds: to send a whole request, to
   start the next one on an open connection, and to take an answer.
   croft.toml sets them in seconds under the target's `server` table. */
#ifndef CROFT_SERVER_REQUEST_TIMEOUT
#define CROFT_SERVER_REQUEST_TIMEOUT 30000UL
#endif
#ifndef CROFT_SERVER_IDLE_TIMEOUT
#define CROFT_SERVER_IDLE_TIMEOUT 60000UL
#endif
#ifndef CROFT_SERVER_SEND_TIMEOUT
#define CROFT_SERVER_SEND_TIMEOUT 30000UL
#endif

/* How long, in milliseconds, and how many bytes a refused client's
   connection is read for after its answer, throwing what comes away,
   before it closes. */
#define DRAIN_TIME 500UL
#define DRAIN_ROOM 262144UL

/* The most a request's line and headers take, before its body. */
#define HEAD_ROOM 8192

/* The most bytes a request's body holds: std.http's REQUEST_BODY_LENGTH,
   which a target sets in croft.toml and which sizes the request's body. */
#define BODY_ROOM (sizeof ((std_http_Request *) 0)->body.items)

/* The most characters a header's name holds, 64, and its value, the
   target's `header_length`, read from the header map's own type. */
#define NAME_ROOM (sizeof ((croft_http_headers *) 0)->keys[0].text)
#define VALUE_ROOM (sizeof ((croft_http_headers *) 0)->values[0].text)

/* How many headers and cookies a Response holds. */
#define RESPONSE_HEADERS (sizeof ((std_http_Response *) 0)->headers.keys / sizeof ((std_http_Response *) 0)->headers.keys[0])
#define RESPONSE_COOKIES (sizeof ((std_http_Response *) 0)->cookies.items / sizeof ((std_http_Response *) 0)->cookies.items[0])

/* The most an answer's status line and headers take: each of a Response's
   headers as `name: value` and each cookie as `set-cookie: value`, at their
   longest, with room to spare for the status line and the lines the adapter
   adds itself. */
#define ANSWER_ROOM (1024 + RESPONSE_HEADERS * (NAME_ROOM + VALUE_ROOM + 4) + RESPONSE_COOKIES * (CROFT_STRING_CAPACITY + 14))

/* How many connections can be open at once: one for each task slot, and
   one more for the connection waiting for a slot to free. */
#ifdef CROFT_TASK_SLOTS
#define CONNECTIONS (CROFT_TASK_SLOTS + 1)
#else
#define CONNECTIONS 2
#endif

/* What a connection is doing: open for requests, sending an answer's head
   and first part, between the parts of a body `begin` started, sending
   one of those parts, sending the head, then the body, of a file, or
   throwing away what's left of a refused request before it closes. */
#define OPEN 0
#define SENDING 1
#define STREAMING 2
#define PART 3
#define FILE_HEAD 4
#define FILE_BODY 5
#define DRAINING 6

/* The longest path `send_file` opens. */
#define PATH_ROOM 4095

/* How much of a file goes in each part where there's no sendfile. */
#define FILE_PART 16384

#ifndef CROFT_HAS_TASKS
#define CROFT_WAIT_READ 1
#define CROFT_WAIT_WRITE 2
#endif

/* One connection: its socket, or -1 when the slot is free, what it has read
   and not yet handed out, and the answer it's sending: its head, how much
   of the piece being sent has gone, how many bytes of body are still owed
   after it, and whether the body is left out, as for `head`. It also keeps
   the file `send_file` is sending, the slot of the task that read its last
   request, or -1 before any task has read from it, whether that request is
   still to be answered, and when it was accepted. While it's draining,
   `owed` counts the bytes it may still throw away and `drain_until` is when
   it stops. */
typedef struct {
    int socket;
    int state;
    croft_bool closing;
    size_t held;
    char *in;
    size_t head_length;
    size_t sent;
    unsigned long owed;
    croft_bool no_body;
    int file;
    off_t offset;
    int task;
    croft_bool answering;
    char *head;
    unsigned long accepted_at;
    unsigned long drain_until;
} connection;

/* How much a connection keeps of what it has read and not handed out yet. */
#define IN_ROOM (HEAD_ROOM + BODY_ROOM)

static connection connections[CONNECTIONS];

/* The buffers of each connection, apart from the rest of it, so that
   setting up every connection touches none of them: a buffer's memory is
   only used once a connection reads into it or answers through it. */
static char inputs[CONNECTIONS][IN_ROOM];
static char heads[CONNECTIONS][ANSWER_ROOM];
/* How often each connection's place has been used. A `Connection` holds it
   beside the place, so one that's been closed never reaches the next
   connection in its place. It wraps around before the id would pass the
   largest `Int`. */
static unsigned long uses[CONNECTIONS];
#define MOST_USES (2147483647UL / CONNECTIONS)

static int listening = -1;
static croft_bool started = 0;

/* Milliseconds on a steady clock, and when the call being made started:
   the scheduler's, which stays the same each time a task makes the same
   call again, or the machine's own. */
#ifdef CROFT_HAS_TASKS
#define now_ms() croft_tasks_clock()
#define call_started() croft_tasks_call_started()
#else
static unsigned long now_ms(void)
{
    struct timespec now;

    clock_gettime(CLOCK_MONOTONIC, &now);

    return (unsigned long) now.tv_sec * 1000UL + (unsigned long) (now.tv_nsec / 1000000L);
}
#define call_started() now_ms()
#endif

/* Whether `deadline` has passed. */
static croft_bool past(unsigned long deadline)
{
    return (long) (now_ms() - deadline) >= 0;
}

/* Waits for `socket` to be ready for `events`, or with `timed` set no later
   than `deadline`. With `socket` -1, waits only for the time. What the
   program printed goes out before it waits, so a server's lines show up
   while it waits for the next connection. Gives back 1
   when the call gave up its task's turn and should return at once, or 0
   when it should try again. */
static croft_bool wait_on(int socket, int events, croft_bool timed, unsigned long deadline)
{
#ifdef CROFT_HAS_TASKS
    if (timed) {
        return croft_tasks_wait_until(socket, events, deadline);
    }

    return croft_tasks_wait_socket(socket, events);
#else
    struct pollfd wait;
    long left = timed ? (long) (deadline - now_ms()) : -1L;

    wait.fd = socket;
    wait.events = (short) ((events & CROFT_WAIT_READ) ? POLLIN : POLLOUT);
    wait.revents = 0;
    fflush(stdout);
    poll(&wait, socket >= 0 ? 1 : 0, timed ? (left < 0 ? 0 : (int) left) : -1);

    return 0;
#endif
}

/* Makes `socket` return at once rather than block. */
static void without_blocking(int socket)
{
    fcntl(socket, F_SETFL, fcntl(socket, F_GETFL) | O_NONBLOCK);
}

#ifdef CROFT_TASK_SLOTS
static void close_connection(connection *open);

/* How many open connections no task has read from yet. */
static int unread_count = 0;

/* Lets go of every connection whose last request was read by the failed
   task in `slot`: a request it hadn't started to answer gets a 500, then
   the connection closes. */
static void let_go(int slot)
{
    static const char failed[] = "HTTP/1.1 500 Internal Server Error\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
    int index;
    int flags = 0;

#ifdef MSG_NOSIGNAL
    flags = MSG_NOSIGNAL;
#endif

    for (index = 0; index < CONNECTIONS; index++) {
        if (connections[index].socket < 0 || connections[index].task != slot) {
            continue;
        }
        if (connections[index].answering && connections[index].state == OPEN) {
            send(connections[index].socket, failed, sizeof failed - 1, flags);
        }
        close_connection(&connections[index]);
    }
}

/* When close_unread last looked through the connections. */
static unsigned long unread_checked = 0;

/* Closes every connection no task has read from within the request
   timeout, such as one whose task failed before its first read. Looks at
   most once a second, at `now`, which may be a little behind the clock. */
static void close_unread(unsigned long now)
{
    int index;

    if ((long) (now - unread_checked) < 1000L) {
        return;
    }

    unread_checked = now;

    for (index = 0; index < CONNECTIONS; index++) {
        if (connections[index].socket >= 0 && connections[index].task < 0
            && (long) (now - (connections[index].accepted_at + CROFT_SERVER_REQUEST_TIMEOUT)) >= 0) {
            close_connection(&connections[index]);
        }
    }
}
#endif

/* Frees every connection slot, once. */
static void start(void)
{
    int index;

    if (started) {
        return;
    }

    for (index = 0; index < CONNECTIONS; index++) {
        connections[index].socket = -1;
        connections[index].file = -1;
        connections[index].task = -1;
        connections[index].in = inputs[index];
        connections[index].head = heads[index];
    }

#ifdef CROFT_TASK_SLOTS
    croft_tasks_when_failed(let_go);
#endif

    /* Sending to a client that has gone must fail, not stop the program. */
    signal(SIGPIPE, SIG_IGN);
    started = 1;
}

/* Closes a connection and frees its slot. */
static void close_connection(connection *open)
{
    if (open->socket >= 0) {
        close(open->socket);
#ifdef CROFT_TASK_SLOTS
        if (open->task < 0) {
            unread_count--;
        }
#endif
    }

    if (open->file >= 0) {
        close(open->file);
    }

    open->socket = -1;
    open->file = -1;
    open->task = -1;
    open->answering = 0;
    open->held = 0;
    open->state = OPEN;
}

/* The connection a `Connection` names, or 0 when it's closed. */
static connection *find(const std_http_Connection *named)
{
    unsigned long place;

    if (!started || named->id < 0) {
        return 0;
    }

    place = (unsigned long) named->id % CONNECTIONS;

    if (connections[place].socket < 0 || uses[place] != (unsigned long) named->id / CONNECTIONS) {
        return 0;
    }

    return &connections[place];
}

/* The reason phrase that goes after a status. */
static const char *reason(int status)
{
    switch (status) {
    case 100: return "Continue";
    case 101: return "Switching Protocols";
    case 200: return "OK";
    case 201: return "Created";
    case 202: return "Accepted";
    case 204: return "No Content";
    case 206: return "Partial Content";
    case 301: return "Moved Permanently";
    case 302: return "Found";
    case 303: return "See Other";
    case 304: return "Not Modified";
    case 307: return "Temporary Redirect";
    case 308: return "Permanent Redirect";
    case 400: return "Bad Request";
    case 401: return "Unauthorized";
    case 403: return "Forbidden";
    case 404: return "Not Found";
    case 405: return "Method Not Allowed";
    case 406: return "Not Acceptable";
    case 408: return "Request Timeout";
    case 409: return "Conflict";
    case 410: return "Gone";
    case 411: return "Length Required";
    case 413: return "Content Too Large";
    case 414: return "URI Too Long";
    case 415: return "Unsupported Media Type";
    case 422: return "Unprocessable Content";
    case 429: return "Too Many Requests";
    case 431: return "Request Header Fields Too Large";
    case 500: return "Internal Server Error";
    case 501: return "Not Implemented";
    case 502: return "Bad Gateway";
    case 503: return "Service Unavailable";
    case 504: return "Gateway Timeout";
    case 505: return "HTTP Version Not Supported";
    default: return "";
    }
}

/* Answers a request the server won't hand out with `status` and no body,
   as far as one write gets, and starts closing the connection. Closing
   it at once, with some of the request still unread, would reset it, and
   a client can lose the answer to a reset before it reads it. So the
   connection stops sending and is left draining (see `drain`). */
static void refuse(connection *open, int status)
{
    char answer[128];
    int length = sprintf(answer, "HTTP/1.1 %d %s\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                         status, reason(status));

    if (write(open->socket, answer, (size_t) length) < 0) {
        /* The connection closes either way. */
    }

    shutdown(open->socket, SHUT_WR);
    open->state = DRAINING;
    open->held = 0;
    open->owed = DRAIN_ROOM;
    open->drain_until = now_ms() + DRAIN_TIME;
}

/* Reads and throws away what a refused client still sends, until it
   closes its side, DRAIN_ROOM bytes have come or DRAIN_TIME has passed,
   then closes the connection. Waiting for more gives up the task's turn
   like any other read, so a slow client holds only its own task, and only
   for DRAIN_TIME. */
static void drain(connection *open)
{
    long count;

    for (;;) {
        count = (long) read(open->socket, open->in, IN_ROOM);

        if (count > 0) {
            if ((unsigned long) count >= open->owed) {
                break;
            }

            open->owed -= (unsigned long) count;
            continue;
        }

        if (count < 0 && errno == EINTR) {
            continue;
        }

        if (count == 0 || (errno != EAGAIN && errno != EWOULDBLOCK) || past(open->drain_until)) {
            break;
        }

        if (wait_on(open->socket, CROFT_WAIT_READ, 1, open->drain_until)) {
            return;
        }
    }

    close_connection(open);
}

/* Opens a socket listening on `port_number` on every network interface,
   giving it back, or -1 with `error` set to why not. A server running in
   several processes on Linux opens one in each, with SO_REUSEPORT, so the
   kernel spreads connections between them. */
static int open_port(croft_int port_number, croft_u16 *error)
{
    struct sockaddr_in address;
    int opened = socket(AF_INET, SOCK_STREAM, 0);
    int yes = 1;

    if (opened < 0) {
        *error = CROFT_SERVER_CANT_LISTEN;
        return -1;
    }

    setsockopt(opened, SOL_SOCKET, SO_REUSEADDR, &yes, sizeof yes);
#if defined(CROFT_SERVER_PROCESSES) && defined(CROFT_SHARES_PORT)
    setsockopt(opened, SOL_SOCKET, SO_REUSEPORT, &yes, sizeof yes);
#endif

    memset(&address, 0, sizeof address);
    address.sin_family = AF_INET;
    address.sin_addr.s_addr = htonl(INADDR_ANY);
    address.sin_port = htons((unsigned short) port_number);

    if (bind(opened, (struct sockaddr *) &address, sizeof address) != 0
        || listen(opened, SOMAXCONN) != 0) {
        *error = errno == EADDRINUSE ? CROFT_SERVER_PORT_IN_USE : CROFT_SERVER_CANT_LISTEN;
        close(opened);
        return -1;
    }

    without_blocking(opened);
    return opened;
}

#ifdef CROFT_SERVER_PROCESSES
/* How many processes the server runs in: the target's `processes`, or one
   on each core the machine has. */
static long process_count(void)
{
    long count = CROFT_SERVER_PROCESSES;

#ifdef _SC_NPROCESSORS_ONLN
    if (count == 0) {
        count = sysconf(_SC_NPROCESSORS_ONLN);
    }
#endif

    return count < 1 ? 1 : count;
}

/* The most workers a server runs. */
#define MOST_WORKERS 1024

/* The workers the first process started, by place, with when each
   started, or 0 for a place whose worker has ended. */
static pid_t workers[MOST_WORKERS];
static unsigned long worker_started[MOST_WORKERS];

/* Set in a worker, which serves rather than looking after others. */
static croft_bool is_worker = 0;

/* The signal that told the first process to stop, or 0. */
static volatile sig_atomic_t stop_signal = 0;

/* Notes that the first process has been told to stop. */
static void note_stop(int signal_number)
{
    stop_signal = signal_number;
}

/* Starts a worker in `place`, giving back 1 in the new worker and 0 in the
   first process. The new worker carries on from `listen` with tasks and
   memory of its own. On Linux it listens on a socket of its own, apart from
   the first worker, which keeps the one the port was opened with, and it
   stops when the first process does. Elsewhere every worker takes turns at
   the first process's socket. What was printed before is flushed first, so
   it comes out once. */
static croft_bool start_worker(long place, croft_int port_number)
{
    pid_t child;
#ifdef CROFT_SHARES_PORT
    pid_t first = getpid();
    croft_u16 error;
    int own;
#endif

    fflush(stdout);
    fflush(stderr);
    child = fork();

    if (child < 0) {
        workers[place] = 0;
        return 0;
    }

    if (child > 0) {
        workers[place] = child;
        worker_started[place] = now_ms();
        return 0;
    }

    is_worker = 1;
    signal(SIGTERM, SIG_DFL);
    signal(SIGINT, SIG_DFL);
#ifdef CROFT_TASK_SLOTS
    croft_tasks_forked();
#endif
#ifdef CROFT_SHARES_PORT
    prctl(PR_SET_PDEATHSIG, SIGTERM);

    if (getppid() != first) {
        _exit(0);
    }

    if (place != 0 || listening < 0) {
        own = open_port(port_number, &error);

        if (own < 0 && listening < 0) {
            _exit(1);
        }

        if (own >= 0) {
            if (listening >= 0) {
                close(listening);
            }

            listening = own;
        }
    }
#else
    (void) port_number;
#endif

    return 1;
}

/* Stops every worker with `signal_number`, waits for them to end, then
   ends the first process the same way. */
static void stop_workers(int signal_number)
{
    long place;

    for (place = 0; place < MOST_WORKERS; place++) {
        if (workers[place] > 0) {
            kill(workers[place], signal_number);
        }
    }

    while (waitpid(-1, 0, 0) > 0 || errno == EINTR) {
    }

    signal(signal_number, SIG_DFL);
    raise(signal_number);
    exit(1);
}

/* Starts `count` workers, then looks after them in the first process,
   which never gives back from here: a worker that ends because of a signal is
   replaced, after a second when it ended within a second of starting, so a
   worker that can't start doesn't use up the machine. Once every worker
   has ended by itself, the first process ends with the status the last one
   had. Gives back only in a worker. */
static void run_workers(long count, croft_int port_number)
{
    struct sigaction stopping;
    long place;
    long running = 0;
    int status = 0;
    int ended_with = 0;
    pid_t ended;

    for (place = 0; place < count; place++) {
        if (start_worker(place, port_number)) {
            return;
        }

        if (workers[place] > 0) {
            running++;
        }
    }

#ifdef CROFT_SHARES_PORT
    /* The first worker has the port open now: the first process doesn't
       accept, so on Linux it mustn't keep a socket connections go to. */
    close(listening);
    listening = -1;
#endif

    memset(&stopping, 0, sizeof stopping);
    stopping.sa_handler = note_stop;
    sigemptyset(&stopping.sa_mask);
    sigaction(SIGTERM, &stopping, 0);
    sigaction(SIGINT, &stopping, 0);

    while (running > 0) {
        if (stop_signal != 0) {
            stop_workers((int) stop_signal);
        }

        /* Looks once a second, so a signal that comes just before the
           wait is noticed a second later at most. */
        ended = waitpid(-1, &status, WNOHANG);

        if (ended == 0) {
            poll(0, 0, 1000);
            continue;
        }

        if (ended < 0) {
            if (errno == EINTR) {
                continue;
            }

            break;
        }

        for (place = 0; place < count && workers[place] != ended; place++) {
        }

        if (place == count) {
            continue;
        }

        workers[place] = 0;

        if (WIFSIGNALED(status) && stop_signal == 0) {
            if (now_ms() - worker_started[place] < 1000UL) {
                poll(0, 0, 1000);
            }

            if (start_worker(place, port_number)) {
                return;
            }

            if (workers[place] > 0) {
                continue;
            }
        }

        ended_with = WIFEXITED(status) ? WEXITSTATUS(status) : 1;
        running--;
    }

    exit(ended_with);
}
#endif

int croft_server_listen(long port_number)
{
    croft_u16 error = 0;

    start();

    if (listening >= 0) {
        close(listening);
        listening = -1;
    }

    listening = open_port((croft_int) port_number, &error);

    if (listening < 0) {
        return error;
    }

#ifdef CROFT_SERVER_PROCESSES
    if (!is_worker && process_count() > 1) {
        run_workers(process_count() < MOST_WORKERS ? process_count() : MOST_WORKERS, (croft_int) port_number);
    }
#endif

    return 0;
}

long croft_server_accept(void)
{
    int client;
    int index;
    int yes = 1;

    start();

    while (listening >= 0) {
        client = accept(listening, 0, 0);

        if (client < 0) {
            if (errno == EAGAIN || errno == EWOULDBLOCK) {
#ifdef CROFT_TASK_SLOTS
                /* While a connection is still unread, the wait ends in time
                   for the next look for ones read too late. */
                if (unread_count > 0) {
                    close_unread(now_ms());
                }

                if (unread_count > 0) {
                    if (wait_on(listening, CROFT_WAIT_READ, 1, unread_checked + 1000UL)) {
                        return -1;
                    }

                    continue;
                }
#endif
                if (wait_on(listening, CROFT_WAIT_READ, 0, 0)) {
                    return -1;
                }
            } else if (errno == EMFILE || errno == ENFILE || errno == ENOBUFS || errno == ENOMEM) {
                /* No room for another connection yet: wait a little for
                   one to close rather than spin. */
                if (wait_on(-1, 0, 1, now_ms() + 100UL)) {
                    return -1;
                }
            }

            continue;
        }

        for (index = 0; index < CONNECTIONS; index++) {
            if (connections[index].socket < 0) {
                break;
            }
        }

        if (index == CONNECTIONS) {
            close(client);
            continue;
        }

        without_blocking(client);
        setsockopt(client, IPPROTO_TCP, TCP_NODELAY, &yes, sizeof yes);
#ifdef SO_NOSIGPIPE
        setsockopt(client, SOL_SOCKET, SO_NOSIGPIPE, &yes, sizeof yes);
#endif

        connections[index].socket = client;
        connections[index].state = OPEN;
        connections[index].closing = 0;
        connections[index].held = 0;
        connections[index].accepted_at = now_ms();
        uses[index] = (uses[index] + 1) % MOST_USES;

#ifdef CROFT_TASK_SLOTS
        unread_count++;
#endif

        return (long) (uses[index] * CONNECTIONS + (unsigned long) index);
    }

    return -1;
}

/* `c` in lower case. */
static char lower(char c)
{
    return c >= 'A' && c <= 'Z' ? (char) (c - 'A' + 'a') : c;
}

/* Whether the `length` characters at `text` are `word`, which is in lower
   case, ignoring the case of `text`. */
static croft_bool same_word(const char *text, size_t length, const char *word)
{
    size_t index;

    if (strlen(word) != length) {
        return 0;
    }

    for (index = 0; index < length; index++) {
        if (lower(text[index]) != word[index]) {
            return 0;
        }
    }

    return 1;
}

/* Whether `c` may be in a header's name: a token character. */
static croft_bool is_token(char c)
{
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9')
        || (c != 0 && strchr("!#$%&'*+-.^_`|~", c) != 0);
}

/* Where the head ends in what `open` holds: just past the empty line, or 0
   while it hasn't all come in. */
static size_t head_end(const connection *open)
{
    size_t index;

    for (index = 3; index < open->held; index++) {
        if (open->in[index] == '\n' && open->in[index - 1] == '\r'
            && open->in[index - 2] == '\n' && open->in[index - 3] == '\r') {
            return index + 1;
        }
    }

    return 0;
}

/* The method spelled by the `length` characters at `text`, or -1. */
static int method_of(const char *text, size_t length)
{
    static const char *names[] = { "GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS" };
    static const int methods[] = {
        std_http_Method_Get, std_http_Method_Head, std_http_Method_Post, std_http_Method_Put,
        std_http_Method_Patch, std_http_Method_Delete, std_http_Method_Options
    };
    size_t index;

    for (index = 0; index < sizeof names / sizeof names[0]; index++) {
        if (strlen(names[index]) == length && memcmp(names[index], text, length) == 0) {
            return methods[index];
        }
    }

    return -1;
}

/* Keeps the header `name: value` in `headers`, with the name in lower case.
   A header that came before gets this value after `, `. One whose name is
   longer than 64 characters or whose value is longer than the target's
   `header_length`, or past the 16th, is left out, and so is a repeated
   value that won't fit beside the ones before it. */
static void keep_header(croft_http_headers *headers, const char *name, size_t name_length,
                        const char *value, size_t value_length)
{
    croft_length at;
    size_t index;

    if (name_length > NAME_ROOM || value_length > VALUE_ROOM) {
        return;
    }

    for (at = 0; at < headers->length; at++) {
        if ((size_t) headers->keys[at].length != name_length) {
            continue;
        }

        for (index = 0; index < name_length; index++) {
            if (headers->keys[at].text[index] != lower(name[index])) {
                break;
            }
        }

        if (index == name_length) {
            break;
        }
    }

    if (at < headers->length) {
        if (headers->values[at].length + 2 + value_length <= VALUE_ROOM) {
            headers->values[at].text[headers->values[at].length] = ',';
            headers->values[at].text[headers->values[at].length + 1] = ' ';
            memcpy(headers->values[at].text + headers->values[at].length + 2, value, value_length);
            headers->values[at].length = (croft_length) (headers->values[at].length + 2 + value_length);
        }

        return;
    }

    if ((size_t) at >= sizeof headers->keys / sizeof headers->keys[0]) {
        return;
    }

    for (index = 0; index < name_length; index++) {
        headers->keys[at].text[index] = lower(name[index]);
    }

    headers->keys[at].length = (croft_length) name_length;
    memcpy(headers->values[at].text, value, value_length);
    headers->values[at].length = (croft_length) value_length;
    headers->length++;
}

/* Reads the request whose head `open` holds up to `end` into `request`.
   Gives back 0 when it can be handed out, or the status to refuse it with.
   Sets `*body` to how long its body is, which may not have all come in
   yet. */
static int parse(connection *open, size_t end, std_http_Request *request, size_t *body)
{
    const char *text = open->in;
    size_t at = 0;
    size_t start;
    size_t line_end;
    size_t colon;
    size_t value_start;
    size_t value_end;
    size_t digit;
    int method;
    croft_bool has_length = 0;
    croft_bool keep_alive = 0;
    croft_bool closing = 0;
    croft_bool old;
    unsigned long length = 0;
    unsigned long given;

    /* A client may send an empty line before the request. */
    while (at + 1 < end && text[at] == '\r' && text[at + 1] == '\n') {
        at += 2;
    }

    start = at;

    while (at < end && text[at] != ' ' && text[at] != '\r') {
        at++;
    }

    method = method_of(text + start, at - start);

    if (method < 0) {
        return at > start && text[at] == ' ' ? 501 : 400;
    }

    request->method = (std_http_Method) method;
    at++;
    start = at;

    if (at >= end || text[at] != '/') {
        return 400;
    }

    while (at < end && text[at] != ' ' && text[at] != '?' && text[at] != '\r') {
        at++;
    }

    if (at - start > sizeof request->path.text) {
        return 414;
    }

    memcpy(request->path.text, text + start, at - start);
    request->path.length = (croft_length) (at - start);

    if (at < end && text[at] == '?') {
        at++;
        start = at;

        while (at < end && text[at] != ' ' && text[at] != '\r') {
            at++;
        }

        if (at - start > sizeof request->query.text) {
            return 414;
        }

        memcpy(request->query.text, text + start, at - start);
        request->query.length = (croft_length) (at - start);
    }

    if (at + 10 >= end || text[at] != ' ' || memcmp(text + at + 1, "HTTP/", 5) != 0) {
        return 400;
    }

    if (text[at + 6] != '1' || text[at + 7] != '.' || (text[at + 8] != '0' && text[at + 8] != '1')
        || text[at + 9] != '\r') {
        return 505;
    }

    old = text[at + 8] == '0';
    at += 11;

    while (at + 1 < end && !(text[at] == '\r' && text[at + 1] == '\n')) {
        line_end = at;

        while (line_end < end && text[line_end] != '\r') {
            line_end++;
        }

        colon = at;

        while (colon < line_end && is_token(text[colon])) {
            colon++;
        }

        if (colon == at || colon >= line_end || text[colon] != ':') {
            return 400;
        }

        value_start = colon + 1;

        while (value_start < line_end && (text[value_start] == ' ' || text[value_start] == '\t')) {
            value_start++;
        }

        value_end = line_end;

        while (value_end > value_start && (text[value_end - 1] == ' ' || text[value_end - 1] == '\t')) {
            value_end--;
        }

        if (same_word(text + at, colon - at, "content-length")) {
            given = 0;

            if (value_end == value_start) {
                return 400;
            }

            for (digit = value_start; digit < value_end; digit++) {
                if (text[digit] < '0' || text[digit] > '9' || given > 100000000UL) {
                    return 400;
                }

                given = given * 10UL + (unsigned long) (text[digit] - '0');
            }

            if (has_length && given != length) {
                return 400;
            }

            has_length = 1;
            length = given;
        } else if (same_word(text + at, colon - at, "transfer-encoding")) {
            return 501;
        } else if (same_word(text + at, colon - at, "connection")) {
            if (same_word(text + value_start, value_end - value_start, "close")) {
                closing = 1;
            } else if (same_word(text + value_start, value_end - value_start, "keep-alive")) {
                keep_alive = 1;
            }
        }

        keep_header(&request->headers, text + at, colon - at, text + value_start, value_end - value_start);
        at = line_end + 2;
    }

    if (length > BODY_ROOM) {
        return 413;
    }

    open->closing = closing || (old && !keep_alive);
    *body = (size_t) length;

    return 0;
}

/* Whether the last croft_server_read filled its request. */
static int read_some;

void croft_server_read(const std_http_Connection *named, std_http_Request *out)
{
    connection *open = find(named);
    size_t end;
    size_t body = 0;
    int refused;
    long count;
    unsigned long started_at = call_started();
    unsigned long deadline;
    croft_bool parsed = 0;

    croft_clear(out, sizeof (*out));
    read_some = 0;

    if (open == 0) {
        return;
    }

#ifdef CROFT_TASK_SLOTS
    if (open->task < 0) {
        unread_count--;
    }

    open->task = croft_tasks_slot();
    close_unread(started_at);
#endif

    if (open->state == DRAINING) {
        drain(open);
        return;
    }

    /* The client asked to close after the last answer, or the last answer
       stopped before its body was all sent. */
    if (open->closing || open->state != OPEN) {
        close_connection(open);
        return;
    }

    for (;;) {
        end = head_end(open);

        if (end > 0) {
            /* A head parsed before the rest of its body came is parsed again
               into a clean request. */
            if (parsed) {
                croft_clear(out, sizeof (*out));
            }

            parsed = 1;
            refused = parse(open, end, out, &body);

            if (refused != 0) {
                croft_clear(out, sizeof (*out));
                refuse(open, refused);
                drain(open);
                return;
            }

            if (open->held >= end + body) {
                memcpy(out->body.items, open->in + end, body);
                out->body.length = (croft_length) body;
                out->connection = *named;
                read_some = 1;
                open->answering = 1;
#ifdef CROFT_INDEX_croft_http_headers
                CROFT_INDEX_croft_http_headers(&out->headers);
#endif
                memmove(open->in, open->in + end + body, open->held - end - body);
                open->held -= end + body;
                return;
            }

            /* The rest of the body is still to come. */
        } else if (open->held >= HEAD_ROOM) {
            refuse(open, 431);
            drain(open);
            return;
        }

        count = (long) read(open->socket, open->in + open->held, IN_ROOM - open->held);

        if (count > 0) {
            open->held += (size_t) count;
            continue;
        }

        if (count == 0 || (errno != EAGAIN && errno != EWOULDBLOCK && errno != EINTR)) {
            close_connection(open);
            return;
        }

        if (errno == EINTR) {
            continue;
        }

        deadline = started_at + (open->held == 0 ? CROFT_SERVER_IDLE_TIMEOUT : CROFT_SERVER_REQUEST_TIMEOUT);

        if (past(deadline)) {
            if (open->held == 0) {
                close_connection(open);
            } else {
                refuse(open, 408);
                drain(open);
            }

            return;
        }

        if (wait_on(open->socket, CROFT_WAIT_READ, 1, deadline)) {
            return;
        }
    }
}

int croft_server_read_some(void)
{
    return read_some;
}

/* Whether a header's name or value, or a cookie, would break the answer's
   lines. */
static croft_bool breaks_line(const char *text, croft_length length)
{
    croft_length index;

    for (index = 0; index < length; index++) {
        if (text[index] == '\r' || text[index] == '\n' || text[index] == 0) {
            return 1;
        }
    }

    return 0;
}

/* Adds `name: value` to the answer's head, when there's room. */
static void add_line(connection *open, const char *name, size_t name_length, const char *value, size_t value_length)
{
    if (open->head_length + name_length + value_length + 4 > ANSWER_ROOM - 64) {
        return;
    }

    memcpy(open->head + open->head_length, name, name_length);
    open->head_length += name_length;
    open->head[open->head_length++] = ':';
    open->head[open->head_length++] = ' ';
    memcpy(open->head + open->head_length, value, value_length);
    open->head_length += value_length;
    open->head[open->head_length++] = '\r';
    open->head[open->head_length++] = '\n';
}

/* Writes `number` in decimal into `into`, and gives back how many digits
   that took. Quicker than sprintf, which an answer's head would otherwise
   call twice. */
static size_t digits_of(unsigned long number, char *into)
{
    char backwards[24];
    size_t count = 0;
    size_t at;

    do {
        backwards[count++] = (char) ('0' + number % 10);
        number /= 10;
    } while (number > 0);

    for (at = 0; at < count; at++) {
        into[at] = backwards[count - 1 - at];
    }

    return count;
}

/* Writes the head of the answer `response` to `request` into `open`, for a
   body of `length` bytes. */
static void write_head(connection *open, const std_http_Request *request, const std_http_Response *response,
                       unsigned long length)
{
    croft_length entry;
    croft_bool no_body = response->status < 200 || response->status == 204 || response->status == 304;
    const char *name;
    croft_length name_length;
    const char *value;
    croft_length value_length;
    char number[24];
    const char *reason_text;

    reason_text = reason(response->status);
    memcpy(open->head, "HTTP/1.1 ", 9);
    open->head_length = 9 + digits_of((unsigned long) response->status, open->head + 9);
    open->head[open->head_length++] = ' ';
    memcpy(open->head + open->head_length, reason_text, strlen(reason_text));
    open->head_length += strlen(reason_text);
    open->head[open->head_length++] = '\r';
    open->head[open->head_length++] = '\n';

    for (entry = 0; entry < response->headers.length; entry++) {
        name = response->headers.keys[entry].text;
        name_length = response->headers.keys[entry].length;
        value = response->headers.values[entry].text;
        value_length = response->headers.values[entry].length;

        if (name_length == 0 || breaks_line(name, name_length) || breaks_line(value, value_length)
            || same_word(name, name_length, "content-length")
            || same_word(name, name_length, "transfer-encoding")
            || same_word(name, name_length, "connection")) {
            continue;
        }

        add_line(open, name, name_length, value, value_length);
    }

    for (entry = 0; entry < response->cookies.length; entry++) {
        if (!breaks_line(response->cookies.items[entry].text, response->cookies.items[entry].length)) {
            add_line(open, "set-cookie", 10, response->cookies.items[entry].text,
                     response->cookies.items[entry].length);
        }
    }

    if (!no_body) {
        add_line(open, "content-length", 14, number, digits_of(length, number));
    }

    if (open->closing) {
        add_line(open, "connection", 10, "close", 5);
    }

    open->head[open->head_length++] = '\r';
    open->head[open->head_length++] = '\n';

    open->no_body = no_body || request->method == std_http_Method_Head;
    open->owed = open->no_body ? 0 : length;
    open->sent = 0;
    open->state = SENDING;
}

/* Sends what's left of `first`, then `second`, counting from `open->sent`,
   which is kept between calls. Gives back 0 once it's all sent, 1 when the
   call gave up its task's turn and should return, or -1 once the
   connection has closed. */
static int send_out(connection *open, const char *first, size_t first_length, const unsigned char *second,
                    size_t second_length)
{
    unsigned long started_at = call_started();
    struct iovec parts[2];
    struct msghdr message;
    long count;
    int flags = 0;

#ifdef MSG_NOSIGNAL
    flags = MSG_NOSIGNAL;
#endif

    while (open->sent < first_length + second_length) {
        memset(&message, 0, sizeof message);

        if (open->sent < first_length) {
            parts[0].iov_base = (void *) (first + open->sent);
            parts[0].iov_len = first_length - open->sent;
            parts[1].iov_base = (void *) second;
            parts[1].iov_len = second_length;
            message.msg_iovlen = second_length > 0 ? 2 : 1;
        } else {
            parts[0].iov_base = (void *) (second + (open->sent - first_length));
            parts[0].iov_len = first_length + second_length - open->sent;
            message.msg_iovlen = 1;
        }

        message.msg_iov = parts;
        count = (long) sendmsg(open->socket, &message, flags);

        if (count > 0) {
            open->sent += (size_t) count;
            continue;
        }

        if (count < 0 && errno == EINTR) {
            continue;
        }

        if (count < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)
            && !past(started_at + CROFT_SERVER_SEND_TIMEOUT)) {
            if (wait_on(open->socket, CROFT_WAIT_WRITE, 1, started_at + CROFT_SERVER_SEND_TIMEOUT)) {
                return 1;
            }

            continue;
        }

        close_connection(open);
        return -1;
    }

    return 0;
}

/* After the last of an answer: ready for the next request, or closed when
   the client asked. */
static void finish(connection *open)
{
    open->state = OPEN;
    open->answering = 0;

    if (open->closing) {
        close_connection(open);
    }
}

void croft_server_respond(const std_http_Request *request, const std_http_Response *response)
{
    connection *open = find(&request->connection);
    size_t body;

    if (open == 0) {
        return;
    }

    if (open->state == STREAMING || open->state == PART) {
        close_connection(open);
        return;
    }

    if (open->state != SENDING) {
        write_head(open, request, response, response->body.length);
    }

    body = open->no_body ? 0 : response->body.length;

    if (send_out(open, open->head, open->head_length, response->body.items, body) == 0) {
        finish(open);
    }
}

void croft_server_begin(const std_http_Request *request, const std_http_Response *response, long length)
{
    connection *open = find(&request->connection);
    size_t body;

    if (open == 0) {
        return;
    }

    if (open->state == STREAMING || open->state == PART) {
        close_connection(open);
        return;
    }

    if (open->state != SENDING) {
        write_head(open, request, response, (unsigned long) length);
    }

    body = open->no_body ? 0 : response->body.length;

    if (send_out(open, open->head, open->head_length, response->body.items, body) != 0) {
        return;
    }

    open->owed -= body;
    open->state = STREAMING;

    if (open->owed == 0) {
        finish(open);
    }
}

void croft_server_send(const std_http_Request *request, const unsigned char *part, long part_length)
{
    connection *open = find(&request->connection);
    size_t length;
    croft_bool too_long;

    if (open == 0 || (open->state != STREAMING && open->state != PART)) {
        return;
    }

    length = (size_t) part_length;
    too_long = !open->no_body && length > open->owed;

    if (open->no_body) {
        length = 0;
    } else if (too_long) {
        length = (size_t) open->owed;
    }

    if (open->state == STREAMING) {
        open->sent = 0;
        open->state = PART;
    }

    if (send_out(open, 0, 0, part, length) != 0) {
        return;
    }

    open->owed -= length;
    open->state = STREAMING;

    /* A body longer than `begin` said would break the next answer. */
    if (too_long) {
        close_connection(open);
        return;
    }

    if (open->owed == 0) {
        finish(open);
    }
}

/* Opens the file at `path` to send, setting `length` to how many bytes it
   holds. Gives back 0, or the error to fail with: NoFile when nothing the
   program may read is there, and NotAFile for a folder or anything else
   that isn't a file. It never waits on a FIFO, as it opens without
   blocking and checks what it opened before reading from it. */
static croft_u16 open_to_send(const unsigned char *path, long path_length, int *file, unsigned long *length)
{
    char name[PATH_ROOM + 1];
    struct stat info;

    *file = -1;

    if (path_length <= 0 || path_length > PATH_ROOM || memchr(path, 0, (size_t) path_length) != 0) {
        return CROFT_SERVER_NO_FILE;
    }

    memcpy(name, path, (size_t) path_length);
    name[path_length] = 0;

    *file = open(name, O_RDONLY | O_NONBLOCK);

    if (*file < 0) {
        return errno == EISDIR ? CROFT_SERVER_NOT_A_FILE : CROFT_SERVER_NO_FILE;
    }

    if (fstat(*file, &info) != 0 || !S_ISREG(info.st_mode) || info.st_size < 0
        || (off_t) (unsigned long) info.st_size != info.st_size) {
        croft_u16 error = S_ISREG(info.st_mode) ? CROFT_SERVER_NO_FILE : CROFT_SERVER_NOT_A_FILE;

        close(*file);
        *file = -1;

        return error;
    }

    *length = (unsigned long) info.st_size;

    return 0;
}

/* Sends up to `most` bytes of the connection's file from its offset, and
   gives back how many went, or -1 with errno saying why none did. */
static long send_some_file(connection *open, unsigned long most)
{
#if defined(CROFT_LINUX_SENDFILE)
    off_t at = open->offset;

    return (long) sendfile(open->socket, open->file, &at, most > 0x40000000UL ? 0x40000000UL : (size_t) most);
#elif defined(CROFT_MACOS_SENDFILE)
    off_t length = (off_t) (most > 0x40000000UL ? 0x40000000UL : most);

    /* A socket that can't take it all fails with EAGAIN, with `length` set
       to what it took. */
    if (sendfile(open->file, open->socket, open->offset, &length, 0, 0) != 0 && length == 0) {
        return -1;
    }

    return (long) length;
#else
    char part[FILE_PART];
    long count = -1;
    int flags = 0;

#ifdef MSG_NOSIGNAL
    flags = MSG_NOSIGNAL;
#endif

    if (lseek(open->file, open->offset, SEEK_SET) == open->offset) {
        count = (long) read(open->file, part, most > FILE_PART ? FILE_PART : (size_t) most);
    }

    if (count <= 0) {
        errno = count == 0 ? EIO : errno;

        return -1;
    }

    return (long) send(open->socket, part, (size_t) count, flags);
#endif
}

/* Sends what's left of the connection's file. Gives back 0 once it's all
   sent, 1 when the call gave up its task's turn and should return, or -1
   once the connection has closed. */
static int send_file_out(connection *open)
{
    unsigned long started_at = call_started();
    long count;

    while (open->owed > 0) {
        count = send_some_file(open, open->owed);

        if (count > 0) {
            open->owed -= (unsigned long) count;
            open->offset += (off_t) count;
            continue;
        }

        if (count < 0 && errno == EINTR) {
            continue;
        }

        if (count < 0 && (errno == EAGAIN || errno == EWOULDBLOCK)
            && !past(started_at + CROFT_SERVER_SEND_TIMEOUT)) {
            if (wait_on(open->socket, CROFT_WAIT_WRITE, 1, started_at + CROFT_SERVER_SEND_TIMEOUT)) {
                return 1;
            }

            continue;
        }

        close_connection(open);
        return -1;
    }

    return 0;
}

int croft_server_send_file(const std_http_Request *request, const std_http_Response *response,
                           const unsigned char *path, long path_length)
{
    connection *open = find(&request->connection);
    unsigned long length = 0;
    croft_u16 error;
    int file;

    if (open == 0) {
        return 0;
    }

    if (open->state == STREAMING || open->state == PART || open->state == SENDING) {
        close_connection(open);
        return 0;
    }

    if (open->state == OPEN) {
        error = open_to_send(path, path_length, &file, &length);

        if (error != 0) {
            return error;
        }

        write_head(open, request, response, length);
        open->file = file;
        open->offset = 0;
        open->state = FILE_HEAD;
    }

    if (open->state == FILE_HEAD) {
        if (send_out(open, open->head, open->head_length, 0, 0) != 0) {
            return 0;
        }

        open->state = FILE_BODY;
    }

    if (send_file_out(open) != 0) {
        return 0;
    }

    close(open->file);
    open->file = -1;
    finish(open);

    return 0;
}
