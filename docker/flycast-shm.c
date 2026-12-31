/* Docker gives a container 64 MB of /dev/shm, and Flycast and Dolphin map their machines'
 * memory from there: a few captures at once fill it and die of SIGBUS (the Triforce, with
 * its media board's memory, on its own). Preloaded in the place image, this gives those
 * segments an anonymous file instead, which has no such cap. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/types.h>

int shm_open(const char *name, int flags, mode_t mode)
{
    static int (*next)(const char *, int, mode_t);
    if (!strcmp(name, "/dcnzorz_mem") || !strncmp(name, "/dolphin-emu.", 13))
        return memfd_create("core", MFD_CLOEXEC);
    if (!next)
        next = (int (*)(const char *, int, mode_t))dlsym(RTLD_NEXT, "shm_open");
    return next(name, flags, mode);
}
