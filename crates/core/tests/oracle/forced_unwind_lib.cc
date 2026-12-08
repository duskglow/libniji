// A C++ library for forced_unwind_dlopen.c: lib_exit's local object has a destructor ('a'), so
// its frame has unwind work.
#include <pthread.h>
#include <unistd.h>

namespace {
struct Note {
    void (*add)(char);
    ~Note() { add('a'); }
};
}

extern "C" void lib_exit(void (*add)(char), int cancel)
{
    Note n{add};
    if (cancel)
        pause();
    else
        pthread_exit(reinterpret_cast<void *>(7));
}
