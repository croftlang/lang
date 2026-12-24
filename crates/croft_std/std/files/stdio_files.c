/* Std.Files through C89's stdio, for the StdioFiles adapter. */
#if defined(__unix__) || defined(__unix) || defined(__APPLE__) || defined(__MINT__) || defined(__wasi__)
#define CROFT_HAS_FOLDERS
#ifndef _POSIX_C_SOURCE
#define _POSIX_C_SOURCE 1
#endif
#endif

/* POSIX machines can make a file only when nothing is there yet, follow
   symbolic links and keep permissions, which `write` uses. The browser's
   WASI machine and retro machines, MiNT among them, keep to C89's calls.
   realpath is one of X/Open's. */
#if (defined(__unix__) || defined(__unix) || defined(__APPLE__)) && !defined(__MINT__) && !defined(__wasi__)
#define CROFT_HAS_POSIX_FILES
#ifndef _XOPEN_SOURCE
#define _XOPEN_SOURCE 500
#endif
#endif

#include <errno.h>
#include <stdio.h>
#include <string.h>
#include "program.h"
#include "croft_files.h"

#ifdef CROFT_HAS_FOLDERS
#include <dirent.h>
#include <sys/stat.h>
#endif

/* The longest path fopen is given. */
#define CROFT_PATH_CAPACITY 255

/* How the last native that can fail went: 0 when it worked, or else its
   error, as one of croft_files.h's numbers. Each such native sets it, and
   gives it back too unless it gives back something else. */
static int failed;

int croft_files_failure(void)
{
    return failed;
}

/* The room the adapter gives for bytes, as a length. */
#define CROFT_ROOM(room) ((croft_length) ((room) < 0 ? 0 : (room)))

/* Keeps `code` as how the native went, and gives it back. */
static int fail(int code)
{
    failed = code;

    return code;
}

#ifdef CROFT_HAS_POSIX_FILES
#include <fcntl.h>
#include <limits.h>
#include <stdlib.h>
#include <unistd.h>

/* The room `write` keeps for a path: the file a link points to may have a
   longer path than the link. */
#define CROFT_WRITE_PATH_CAPACITY PATH_MAX
#else
#define CROFT_WRITE_PATH_CAPACITY (CROFT_PATH_CAPACITY + 1)
#endif

/* A Croft string as a C string, for fopen. Gives 0 for a path longer than
   CROFT_PATH_CAPACITY, or with a NUL byte in it, which would end it early,
   so a path is never cut short into the name of another file. */
static croft_bool to_path(const unsigned char *text, unsigned int length, char *out)
{
    croft_length index;
    croft_length count;

    out[0] = '\0';

    if (length > CROFT_PATH_CAPACITY) {
        return 0;
    }

    count = (croft_length) length;

    for (index = 0; index < count; index++) {
        if (text[index] == '\0') {
            out[0] = '\0';

            return 0;
        }

        out[index] = (char) text[index];
    }

    out[count] = '\0';

    return 1;
}

/* Whether the call that just failed, with errno cleared before it, failed
   because there is nothing at the path. ENOENT and ENOTDIR are POSIX, not
   C89, so a machine without them can't tell, and counts every failure as a
   missing file. */
static croft_bool is_missing(void)
{
#ifdef ENOENT
    if (errno == ENOENT) {
        return 1;
    }

#ifdef ENOTDIR
    if (errno == ENOTDIR) {
        return 1;
    }
#endif
    return 0;
#else
    return 1;
#endif
}

/* The error for a path that couldn't be opened: NotFound when there is
   nothing there, Unreadable when it is there but can't be opened, such as
   one the program has no permission for. */
static int open_error(void)
{
    return is_missing() ? CROFT_FILES_NOT_FOUND : CROFT_FILES_UNREADABLE;
}

#ifdef CROFT_HAS_FOLDERS
/* Looks at `name`, a C string, with stat, which never opens anything:
   opening a FIFO waits until something writes to it, and opening a device
   may wait too, so neither may ever reach fopen. Gives 0 when stat fails,
   with errno saying why, and otherwise 1, with `file` set when what's
   there is a file and `folder` when it's a folder. */
static croft_bool stat_path(const char *name, croft_bool *file, croft_bool *folder)
{
    struct stat info;

    if (stat(name, &info) != 0) {
        return 0;
    }

    *file = S_ISREG(info.st_mode) ? 1 : 0;
    *folder = S_ISDIR(info.st_mode) ? 1 : 0;

    return 1;
}
#endif

/* Whether fopen may be given `name`: anything there that isn't a file,
   such as a folder, a FIFO or a device, may not, since opening a FIFO or a
   device can wait for ever. Nothing there may be, so fopen says why it
   fails or makes the file. A machine without stat opens whatever's there. */
static croft_bool may_open(const char *name)
{
#ifdef CROFT_HAS_FOLDERS
    croft_bool file;
    croft_bool folder;

    if (!stat_path(name, &file, &folder)) {
        return 1;
    }

    return file;
#else
    (void) name;

    return 1;
#endif
}

/* Reads the whole file into `out`, which has room for `room` bytes,
   failing with NoRoom when it holds more than that. Gives back how many
   bytes it read. */
long croft_files_read(const unsigned char *path, unsigned int path_length, unsigned char *out, long room)
{
    char name[CROFT_PATH_CAPACITY + 1];
    FILE *file;
    croft_length size = CROFT_ROOM(room);
    croft_length count;

    failed = 0;

    if (!to_path(path, path_length, name) || !may_open(name)) {
        fail(CROFT_FILES_UNREADABLE);

        return 0;
    }

    errno = 0;

    file = fopen(name, "rb");

    if (file == 0) {
        fail(open_error());

        return 0;
    }

    count = (croft_length) fread(out, 1, size, file);

    if (ferror(file)) {
        fail(CROFT_FILES_UNREADABLE);
    } else if (count == size && fgetc(file) != EOF) {
        fail(CROFT_FILES_NO_ROOM);
    }

    fclose(file);

    return (long) count;
}

/* Adds `data` to the end of the file, making it when it isn't there. */
int croft_files_append(const unsigned char *path, unsigned int path_length, const unsigned char *data, unsigned int data_length)
{
    char name[CROFT_PATH_CAPACITY + 1];
    FILE *file;
    size_t written;

    failed = 0;

    if (!to_path(path, path_length, name) || !may_open(name)) {
        return fail(CROFT_FILES_UNREADABLE);
    }

    errno = 0;

    file = fopen(name, "ab");

    if (file == 0) {
        /* A folder on the way that isn't there makes it NotFound. */
        return fail(open_error());
    }

    written = fwrite(data, 1, (size_t) data_length, file);

    if (fclose(file) != 0 || written != (size_t) data_length) {
        return fail(CROFT_FILES_NO_ROOM);
    }

    return 0;
}

/* The temporary file a file is written to before it takes the file's place:
   the same path with its last character changed to `~`, or to `!` when it
   already is one. It keeps the path's length, so it fits wherever the path
   does, even on a disk whose names have at most 8 and 3 characters, and
   it's in the same folder, so rename can move it over the file. Gives 0 for
   an empty path, and one ending in `/`, which can't name a file. */
static croft_bool temporary_path(const char *name, char *out)
{
    size_t last = strlen(name);

    if (last == 0 || name[last - 1] == '/') {
        return 0;
    }

    last--;
    strcpy(out, name);
    out[last] = name[last] == '~' ? '!' : '~';

    return 1;
}

/* Moves the finished temporary file over the file at `name`, failing with
   Unreadable, and removing the temporary file, when it can't. Where rename
   won't replace a file, as on Windows, the old file is removed first, but
   only now that the new one is written in full. A machine with folders
   never needs that, and there remove would also remove an empty folder at
   `name`. */
static int replace_with(const char *temporary, const char *name)
{
    if (rename(temporary, name) == 0) {
        return 0;
    }

#ifndef CROFT_HAS_FOLDERS
    if (remove(name) == 0 && rename(temporary, name) == 0) {
        return 0;
    }
#endif

    remove(temporary);

    return fail(CROFT_FILES_UNREADABLE);
}

/* Whether a file there may be written, without changing it: nothing there
   may be, and a file the program may not write, or a folder, may not.
   Neither may a FIFO or a device, which fopen could wait on for ever and
   the rename would replace with a file. */
static croft_bool is_writable(const char *name)
{
    FILE *file;

    if (!may_open(name)) {
        return 0;
    }

    errno = 0;

    file = fopen(name, "r+b");

    if (file == 0) {
        return is_missing();
    }

    fclose(file);

    return 1;
}

#ifdef CROFT_HAS_POSIX_FILES
/* Changes `name`, when it's a symbolic link, to the path of the file it
   points to, so the file is replaced and the link stays. `scratch` has
   room for PATH_MAX bytes. Gives 0, with errno set, for a link to nothing
   or one it can't follow. */
static croft_bool follow_link(char *name, char *scratch)
{
    struct stat info;

    if (lstat(name, &info) != 0 || !S_ISLNK(info.st_mode)) {
        return 1;
    }

    errno = 0;

    if (realpath(name, scratch) == 0) {
        return 0;
    }

    strcpy(name, scratch);

    return 1;
}

/* Opens a new temporary file for writing, failing when anything is
   already there, so it never replaces a file of the program's own. It
   takes the permissions of the file at `name`, or a new file's usual ones
   when there's none. */
static FILE *open_temporary(const char *temporary, const char *name)
{
    struct stat info;
    croft_bool kept = stat(name, &info) == 0;
    mode_t mode = kept ? (mode_t) (info.st_mode & 0777) : (mode_t) 0666;
    int handle;
    FILE *file;

    errno = 0;

    handle = open(temporary, O_WRONLY | O_CREAT | O_EXCL, mode);

    if (handle < 0) {
        return 0;
    }

    /* open took the umask's bits away. A disk without permissions may
       refuse them back, and the file is still written. */
    if (kept) {
        (void) fchmod(handle, mode);
    }

    file = fdopen(handle, "wb");

    if (file == 0) {
        close(handle);
        remove(temporary);
    }

    return file;
}
#endif

/* Writes the whole file into a temporary file beside it, then moves that
   over the file, so a write that fails part way, such as on a full disk,
   leaves the file as it was. */
int croft_files_write(const unsigned char *path, unsigned int path_length, const unsigned char *data, unsigned int data_length)
{
    char name[CROFT_WRITE_PATH_CAPACITY];
    char temporary[CROFT_WRITE_PATH_CAPACITY];
    FILE *file;
    size_t written;

    failed = 0;

    if (!to_path(path, path_length, name)) {
        return fail(CROFT_FILES_UNREADABLE);
    }

#ifdef CROFT_HAS_POSIX_FILES
    if (!follow_link(name, temporary)) {
        return fail(open_error());
    }
#endif

    if (!is_writable(name)) {
        return fail(CROFT_FILES_UNREADABLE);
    }

    if (!temporary_path(name, temporary)) {
        return fail(CROFT_FILES_NOT_FOUND);
    }

    errno = 0;

#ifdef CROFT_HAS_POSIX_FILES
    file = open_temporary(temporary, name);
#else
    file = fopen(temporary, "wb");
#endif

    if (file == 0) {
        /* A folder on the way that isn't there makes it NotFound, and a
           file already at the temporary name Unreadable. */
        return fail(open_error());
    }

    written = fwrite(data, 1, (size_t) data_length, file);

    if (fclose(file) != 0 || written != (size_t) data_length) {
        remove(temporary);

        return fail(CROFT_FILES_NO_ROOM);
    }

    return replace_with(temporary, name);
}

int croft_files_exists(const unsigned char *path, unsigned int path_length)
{
    char name[CROFT_PATH_CAPACITY + 1];
#ifdef CROFT_HAS_FOLDERS
    croft_bool file;
    croft_bool folder;
#else
    FILE *file;
#endif

    if (!to_path(path, path_length, name)) {
        return 0;
    }

    errno = 0;

#ifdef CROFT_HAS_FOLDERS
    if (!stat_path(name, &file, &folder)) {
        /* A file the program may not reach is still there. */
        return !is_missing();
    }

    /* Something that isn't a file or a folder, such as a FIFO, isn't a
       file here either. */
    return file || folder;
#else
    file = fopen(name, "rb");

    if (file == 0) {
        /* A file the program may not read is still there. */
        return !is_missing();
    }

    fclose(file);

    return 1;
#endif
}

int croft_files_remove(const unsigned char *path, unsigned int path_length)
{
    char name[CROFT_PATH_CAPACITY + 1];

    failed = 0;

    if (!to_path(path, path_length, name)) {
        return fail(CROFT_FILES_UNREADABLE);
    }

    if (!croft_files_exists(path, path_length)) {
        return fail(CROFT_FILES_NOT_FOUND);
    }

    if (remove(name) != 0) {
        return fail(CROFT_FILES_UNREADABLE);
    }

    return 0;
}

#ifdef CROFT_HAS_POSIX_FILES
/* Whether `name` is the file `source` describes, through another path, a
   symbolic link or a hard link. */
static croft_bool is_same_file(const struct stat *source, const char *name)
{
    struct stat info;

    if (stat(name, &info) != 0) {
        return 0;
    }

    return info.st_dev == source->st_dev && info.st_ino == source->st_ino;
}
#endif

/* Copies the file into a temporary file beside the copy, then moves that
   over the copy, so a copy that fails part way, such as on a full disk,
   leaves the file it would replace as it was, and a file copied onto
   itself is never emptied first. A folder is refused before anything's
   made at the copy's path. Where stat can tell that the copy's path is
   the file itself, the file's left alone. */
int croft_files_copy(const unsigned char *from, unsigned int from_length, const unsigned char *to, unsigned int to_length)
{
    char name[CROFT_WRITE_PATH_CAPACITY];
    /* The temporary file's path, and then each part of the file as it's
       copied, so 8-bit machines keep one buffer fewer on the stack. */
    char scratch[CROFT_WRITE_PATH_CAPACITY];
    FILE *source;
    FILE *copy;
    size_t count;
    croft_bool written = 1;
    croft_u16 failure = 0;
#ifdef CROFT_HAS_FOLDERS
    struct stat info;
    croft_bool known;
#endif

    failed = 0;

    /* The copy's path is looked at first, so a FIFO or a device there is
       refused before anything's opened. `name` holds one path at a time,
       which keeps the stack small on 8-bit machines. */
    if (!to_path(to, to_length, name) || !may_open(name)) {
        return fail(CROFT_FILES_UNREADABLE);
    }

    if (!to_path(from, from_length, name) || !may_open(name)) {
        return fail(CROFT_FILES_UNREADABLE);
    }

#ifdef CROFT_HAS_FOLDERS
    known = stat(name, &info) == 0;

    if (known && S_ISDIR(info.st_mode)) {
        return fail(CROFT_FILES_UNREADABLE);
    }
#endif

    errno = 0;
    source = fopen(name, "rb");

    if (source == 0) {
        return fail(open_error());
    }

    if (!to_path(to, to_length, name)) {
        fclose(source);

        return fail(CROFT_FILES_UNREADABLE);
    }

#ifdef CROFT_HAS_POSIX_FILES
    if (known && is_same_file(&info, name)) {
        fclose(source);

        return 0;
    }

    if (!follow_link(name, scratch)) {
        /* Worked out before fclose, which may change errno. */
        fail(open_error());
        fclose(source);

        return failed;
    }
#endif

    if (!is_writable(name)) {
        fclose(source);

        return fail(CROFT_FILES_UNREADABLE);
    }

    if (!temporary_path(name, scratch)) {
        fclose(source);

        return fail(CROFT_FILES_NOT_FOUND);
    }

    errno = 0;

#ifdef CROFT_HAS_POSIX_FILES
    copy = open_temporary(scratch, name);
#else
    copy = fopen(scratch, "wb");
#endif

    if (copy == 0) {
        /* A folder on the way that isn't there makes it NotFound, and a
           file already at the temporary name Unreadable. */
        fail(open_error());
        fclose(source);

        return failed;
    }

    while (written && (count = fread(scratch, 1, sizeof scratch, source)) > 0) {
        written = fwrite(scratch, 1, count, copy) == count;
    }

    if (ferror(source)) {
        failure = CROFT_FILES_UNREADABLE;
    } else if (!written) {
        failure = CROFT_FILES_NO_ROOM;
    }

    fclose(source);

    if (fclose(copy) != 0 && failure == 0) {
        failure = CROFT_FILES_NO_ROOM;
    }

    /* The file's parts took the temporary file's path's place. */
    temporary_path(name, scratch);

    if (failure != 0) {
        remove(scratch);

        return fail(failure);
    }

    return replace_with(scratch, name);
}

#ifdef CROFT_HAS_FOLDERS
/* Whether `path`, a C string, names a folder. */
static croft_bool is_folder_path(const char *path)
{
    struct stat info;
    return stat(path, &info) == 0 && S_ISDIR(info.st_mode);
}
#endif

/* Up to `room` bytes from `offset` bytes into the file, into `out`. Gives
   back how many bytes it read. A stream may seek past its end, and then
   reads nothing, so an offset at or past the end gives no bytes. */
long croft_files_read_part(const unsigned char *path, unsigned int path_length, long offset, unsigned char *out,
    long room)
{
    char name[CROFT_PATH_CAPACITY + 1];
    FILE *file;
    croft_length size = CROFT_ROOM(room);
    croft_length count;

    failed = 0;

    if (!to_path(path, path_length, name) || !may_open(name)) {
        fail(CROFT_FILES_UNREADABLE);

        return 0;
    }

    errno = 0;

    file = fopen(name, "rb");

    if (file == 0) {
        fail(open_error());

        return 0;
    }

    if (offset < 0 || fseek(file, (long) offset, SEEK_SET) != 0) {
        fail(CROFT_FILES_UNREADABLE);
        fclose(file);

        return 0;
    }

    count = (croft_length) fread(out, 1, size, file);

    if (ferror(file)) {
        fail(CROFT_FILES_UNREADABLE);
    }

    fclose(file);

    return (long) count;
}

/* How many bytes the file holds, by seeking to its end: C89 has no other
   way. A folder, which fopen may open on some machines, is Unreadable, and
   so is anything else that isn't a file, such as a FIFO, where stat can
   tell. On a POSIX machine stat gives the size, and access tells whether
   the program may read the file, without opening it. */
long croft_files_size(const unsigned char *path, unsigned int path_length)
{
    char name[CROFT_PATH_CAPACITY + 1];
    FILE *file;
    long end;
#ifdef CROFT_HAS_POSIX_FILES
    struct stat info;
#endif
#ifdef CROFT_HAS_FOLDERS
    croft_bool regular;
    croft_bool folder;
#endif

    failed = 0;

    if (!to_path(path, path_length, name)) {
        fail(CROFT_FILES_UNREADABLE);

        return -1L;
    }

    errno = 0;

#ifdef CROFT_HAS_POSIX_FILES
    (void) file;
    (void) regular;
    (void) folder;

    if (stat(name, &info) != 0 || (S_ISREG(info.st_mode) && access(name, R_OK) != 0)) {
        fail(open_error());

        return -1L;
    }

    if (!S_ISREG(info.st_mode)) {
        fail(CROFT_FILES_UNREADABLE);

        return -1L;
    }

    if (info.st_size > (off_t) CROFT_INT_MAX) {
        fail(CROFT_FILES_NO_ROOM);

        return -1L;
    }

    end = (long) info.st_size;
#else
#ifdef CROFT_HAS_FOLDERS
    if (!stat_path(name, &regular, &folder)) {
        fail(open_error());

        return -1L;
    }

    if (!regular) {
        fail(CROFT_FILES_UNREADABLE);

        return -1L;
    }
#endif

    file = fopen(name, "rb");

    if (file == 0) {
        fail(open_error());

        return -1L;
    }

    end = fseek(file, 0L, SEEK_END) == 0 ? ftell(file) : -1L;

    fclose(file);
#endif

    if (end < 0) {
        fail(CROFT_FILES_UNREADABLE);

        return -1L;
    }

    if (end > (long) CROFT_INT_MAX) {
        fail(CROFT_FILES_NO_ROOM);

        return -1L;
    }

    return end;
}

/* Moves the file with C89's rename. Nothing at `from`, or no folder at
   `to`, is NotFound; anything else, such as a file at `to` on a machine
   that won't replace it, or another disk, is Unreadable. */
int croft_files_rename(const unsigned char *from, unsigned int from_length, const unsigned char *to, unsigned int to_length)
{
    char source[CROFT_PATH_CAPACITY + 1];
    char target[CROFT_PATH_CAPACITY + 1];

    failed = 0;

    if (!to_path(from, from_length, source) || !to_path(to, to_length, target)) {
        return fail(CROFT_FILES_UNREADABLE);
    }

    errno = 0;

    if (rename(source, target) != 0) {
        return fail(open_error());
    }

    return 0;
}

/* Makes each folder on the way, from the first, so `a/b/c` makes `a`, then
   `a/b`, then `a/b/c`. */
int croft_files_make_folder(const unsigned char *path, unsigned int path_length)
{
#ifdef CROFT_HAS_FOLDERS
    char name[CROFT_PATH_CAPACITY + 1];
    size_t at;
    size_t length;
    char kept;

    failed = 0;

    if (!to_path(path, path_length, name)) {
        return fail(CROFT_FILES_UNREADABLE);
    }

    length = strlen(name);

    for (at = 1; at <= length; at++) {
        if (name[at] != '/' && name[at] != '\0') {
            continue;
        }

        kept = name[at];
        name[at] = '\0';

        if (!is_folder_path(name) && mkdir(name, 0777) != 0 && !is_folder_path(name)) {
            return fail(CROFT_FILES_UNREADABLE);
        }

        name[at] = kept;
    }

    return 0;
#else
    (void) path;
    (void) path_length;

    return fail(CROFT_FILES_UNREADABLE);
#endif
}

#ifdef CROFT_HAS_FOLDERS
/* The entry called `name`, `length` bytes long, in `folder`, both C strings,
   as one path in `out`, which has room for CROFT_PATH_CAPACITY bytes and a
   NUL. Gives 0 for a path longer than that, as to_path does, so a long name
   is never written past the end of `out`. */
static croft_bool join_path(const char *folder, const char *name, size_t length, char *out)
{
    size_t at = strlen(folder);
    size_t separator = at > 0 && folder[at - 1] != '/' ? 1 : 0;

    out[0] = '\0';

    if (at + separator + length > CROFT_PATH_CAPACITY) {
        return 0;
    }

    memcpy(out, folder, at);

    if (separator) {
        out[at] = '/';
        at++;
    }

    memcpy(out + at, name, length);
    out[at + length] = '\0';

    return 1;
}

/* Stops listing with `code`, leaving no names behind. */
static void stop_listing(DIR *dir, croft_files_names *names, int code)
{
    closedir(dir);
    names->length = 0;
    fail(code);
}

/* Whether a comes before b, byte by byte, the shorter first when one starts
   the other. */
static croft_bool comes_before(const char *a, croft_length a_length, const char *b, croft_length b_length)
{
    croft_length index;

    for (index = 0; index < a_length && index < b_length; index++) {
        if (a[index] != b[index]) {
            return (unsigned char) a[index] < (unsigned char) b[index];
        }
    }

    return a_length < b_length;
}
#endif

/* Each name is put in order as it is read, so the list is always sorted. A
   name longer than a string holds is NoRoom, and one whose path, joined to
   the folder's, is longer than CROFT_PATH_CAPACITY is Unreadable, like any
   path that's too long. */
void croft_files_list(const unsigned char *folder, unsigned int folder_length, croft_files_names *names)
{
#ifdef CROFT_HAS_FOLDERS
    char name[CROFT_PATH_CAPACITY + 1];
    char path[CROFT_PATH_CAPACITY + 1];
    croft_length capacity = (croft_length) (sizeof (names->items) / sizeof (names->items[0]));
    croft_length room = (croft_length) sizeof (names->items[0].text);
    char found[CROFT_PATH_CAPACITY + 1];
    croft_length found_length;
    croft_length at;
    DIR *dir;

    struct dirent *entry;

    failed = 0;
    names->length = 0;

    if (!to_path(folder, folder_length, name)) {
        fail(CROFT_FILES_UNREADABLE);

        return;
    }

    errno = 0;

    dir = opendir(name);

    if (dir == 0) {
        fail(open_error());

        return;
    }

    while ((entry = readdir(dir)) != 0) {
        size_t length = strlen(entry->d_name);
        croft_bool inner;

        if (strcmp(entry->d_name, ".") == 0 || strcmp(entry->d_name, "..") == 0) {
            continue;
        }

        /* Checked before the name is joined to anything. */
        if (names->length >= capacity || length > (size_t) room) {
            stop_listing(dir, names, CROFT_FILES_NO_ROOM);

            return;
        }

        if (!join_path(name, entry->d_name, length, path)) {
            stop_listing(dir, names, CROFT_FILES_UNREADABLE);

            return;
        }

        inner = is_folder_path(path);

        if (length + inner > (size_t) room) {
            stop_listing(dir, names, CROFT_FILES_NO_ROOM);

            return;
        }

        memcpy(found, entry->d_name, length);

        if (inner) {
            found[length] = '/';
        }

        found_length = (croft_length) (length + inner);
        at = names->length;

        while (at > 0 && comes_before(found, found_length, names->items[at - 1].text, names->items[at - 1].length)) {
            names->items[at] = names->items[at - 1];
            at--;
        }

        memcpy(names->items[at].text, found, found_length);
        names->items[at].length = found_length;
        names->length++;
    }

    closedir(dir);
#else
    (void) folder;
    (void) folder_length;
    names->length = 0;
    fail(CROFT_FILES_UNREADABLE);
#endif
}

/* How many files `open` keeps open at once: one for each task, or as many
   as C promises a program can open. z88dk's `FOPEN_MAX` is the address of
   a symbol its linker fills in, so it can't size an array. There a program
   has 10 files open at most unless it asks for more, and stdin, stdout and
   stderr take three of them, which leaves 7. */
#ifdef CROFT_TASK_SLOTS
#define OPEN_FILES CROFT_TASK_SLOTS
#elif defined(__Z88DK)
#define OPEN_FILES 7
#else
#define OPEN_FILES FOPEN_MAX
#endif

/* The files `open` opened, each 0 when its place is free, and how many
   times each place has been used. A `File`'s id holds its place and that
   count, so a closed `File` doesn't reach a file opened in its place
   since. */
static FILE *open_files[OPEN_FILES];
static unsigned long opened[OPEN_FILES];

#ifdef CROFT_TASK_SLOTS
/* The slot of the task that opened each file, so a task that fails has
   its files closed. */
static int opened_by[OPEN_FILES];

/* Closes every file the failed task in `slot` opened. */
static void close_files_of(int slot)
{
    unsigned long place;

    for (place = 0; place < OPEN_FILES; place++) {
        if (open_files[place] != 0 && opened_by[place] == slot) {
            fclose(open_files[place]);
            open_files[place] = 0;
        }
    }
}
#endif

/* The most times a place is counted as used before the count starts
   again, so an id stays below 2147483648. */
#define MOST_OPENED (2147483647UL / OPEN_FILES)

/* The open file `named` reaches, or 0 when it's been closed. */
static FILE **find_file(const std_files_File *named)
{
    unsigned long id;
    unsigned long place;

    if (named->id < 0) {
        return 0;
    }

    id = (unsigned long) named->id;
    place = id % OPEN_FILES;

    if (open_files[place] == 0 || opened[place] != id / OPEN_FILES) {
        return 0;
    }

    return &open_files[place];
}

long croft_files_open(const unsigned char *path, unsigned int path_length)
{
    char name[CROFT_PATH_CAPACITY + 1];
    unsigned long place;
    FILE *file;

    failed = 0;

    if (!to_path(path, path_length, name) || !may_open(name)) {
        fail(CROFT_FILES_UNREADABLE);

        return -1L;
    }

    for (place = 0; place < OPEN_FILES && open_files[place] != 0; place++) {
    }

    if (place == OPEN_FILES) {
        fail(CROFT_FILES_NO_ROOM);

        return -1L;
    }

    errno = 0;

    file = fopen(name, "rb");

    if (file == 0) {
        fail(open_error());

        return -1L;
    }

    /* Parts go straight into the program's bytes, without stdio's buffer
       in between. z88dk's stdio has no `setvbuf`, and cc65's names
       `_IONBF` but has no `setvbuf` either, so it's left out there. */
#if defined(_IONBF) && !defined(__CC65__)
    setvbuf(file, 0, _IONBF, 0);
#endif

    opened[place] = (opened[place] + 1) % MOST_OPENED;
    open_files[place] = file;

#ifdef CROFT_TASK_SLOTS
    opened_by[place] = croft_tasks_slot();
    croft_tasks_when_failed(close_files_of);
#endif

    return (long) (opened[place] * OPEN_FILES + place);
}

/* Up to `room` bytes from where the open file is, into `out`. Gives back
   how many bytes it read. */
long croft_files_read_from(const std_files_File *file, unsigned char *out, long room)
{
    FILE **open = find_file(file);
    croft_length size = CROFT_ROOM(room);
    croft_length count;

    failed = 0;

    if (open == 0) {
        fail(CROFT_FILES_UNREADABLE);

        return 0;
    }

    count = (croft_length) fread(out, 1, size, *open);

    if (ferror(*open)) {
        fail(CROFT_FILES_UNREADABLE);
    }

    return (long) count;
}

void croft_files_close(const std_files_File *file)
{
    FILE **open = find_file(file);

    if (open != 0) {
        fclose(*open);
        *open = 0;
    }
}
