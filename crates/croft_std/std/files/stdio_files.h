/* The natives std.stdio_files's adapters call. A path comes as its
   characters and how many there are, since a Croft string may hold a NUL,
   which would end a C string early. Each native that can fail keeps how it
   went for croft_files_failure: 0 when it worked, or else the error's
   number below. Those whose result is Unit give that back too. */
#ifndef CROFT_FILES_H
#define CROFT_FILES_H
#include "program.h"

/* What went wrong: each is one of std.files's errors. */
#define CROFT_FILES_NOT_FOUND 1
#define CROFT_FILES_NO_ROOM 2
#define CROFT_FILES_UNREADABLE 3

/* How the last native that can fail went: 0 when it worked, or else its
   error. */
int croft_files_failure(void);

long croft_files_read(const unsigned char *path, unsigned int path_length, unsigned char *out, long room);
long croft_files_read_part(const unsigned char *path, unsigned int path_length, long offset, unsigned char *out,
    long room);
long croft_files_size(const unsigned char *path, unsigned int path_length);
int croft_files_write(const unsigned char *path, unsigned int path_length, const unsigned char *data,
    unsigned int data_length);
int croft_files_append(const unsigned char *path, unsigned int path_length, const unsigned char *data,
    unsigned int data_length);
int croft_files_exists(const unsigned char *path, unsigned int path_length);
int croft_files_remove(const unsigned char *path, unsigned int path_length);
void croft_files_list(const unsigned char *folder, unsigned int folder_length, croft_files_names *out);
int croft_files_make_folder(const unsigned char *path, unsigned int path_length);
int croft_files_copy(const unsigned char *from, unsigned int from_length, const unsigned char *to,
    unsigned int to_length);
int croft_files_rename(const unsigned char *from, unsigned int from_length, const unsigned char *to,
    unsigned int to_length);
long croft_files_open(const unsigned char *path, unsigned int path_length);
long croft_files_read_from(const std_files_File *file, unsigned char *out, long room);
void croft_files_close(const std_files_File *file);

#endif
