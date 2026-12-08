/* A library for forced_unwind_dlopen.c, built with -fexceptions: lib_exit's cleanup attribute is
 * a cleanup of the unwind ('a'), so its frame has unwind work. */
#include <pthread.h>
#include <unistd.h>

static void (*note)(char);
static void done(char *c) { note(*c); }

void lib_exit(void (*add)(char), int cancel)
{
    note = add;
    char c __attribute__((cleanup(done))) = 'a';
    if (cancel)
        pause();
    else
        pthread_exit((void *)7);
}
