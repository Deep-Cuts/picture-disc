/* A made-up libretro core for the runner's and the batch's tests: no game runs in it. What
 * it does is the game's first word. `limits` (or any other word): a ball crossing a bar, the
 * same every run. `crash`, `spin`, `eat`, `sleep`, `quit`, `chatter`: how a core can end or
 * misbehave while it loads a game. `slow`: loads in 0.3 s. `big`: save states of 16 MB.
 * Its version says what the process it runs in may do. */

#define _GNU_SOURCE
#include <sched.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <unistd.h>

#define W 96
#define H 64

struct system_info { const char *name, *version, *extensions; bool fullpath, block; };
struct av_info { unsigned w, h, max_w, max_h; float aspect; double fps, rate; };
struct game_info { const char *path; const void *data; size_t size; const char *meta; };

typedef bool (*environment_fn)(unsigned, void *);
typedef void (*video_fn)(const void *, unsigned, unsigned, size_t);

static environment_fn environment;
static video_fn video;
static uint32_t frame[W * H];
static uint32_t t;
static bool big;

void retro_set_environment(environment_fn f) { environment = f; }
void retro_set_video_refresh(video_fn f) { video = f; }
void retro_set_audio_sample(void *f) { (void)f; }
void retro_set_audio_sample_batch(void *f) { (void)f; }
void retro_set_input_poll(void *f) { (void)f; }
void retro_set_input_state(void *f) { (void)f; }
void retro_set_controller_port_device(unsigned p, unsigned d) { (void)p; (void)d; }
unsigned retro_api_version(void) { return 1; }
void retro_deinit(void) {}
void retro_unload_game(void) {}
void retro_reset(void) { t = 0; }
void *retro_get_memory_data(unsigned id) { (void)id; return NULL; }
size_t retro_get_memory_size(unsigned id) { (void)id; return 0; }

void retro_init(void)
{
    int format = 1; /* XRGB8888 */
    environment(10, &format);
}

void retro_get_system_info(struct system_info *info)
{
    static char version[4600];
    char cwd[4096] = "";
    struct rlimit as, cpu, core;
    if (!getcwd(cwd, sizeof cwd))
        cwd[0] = 0;
    getrlimit(RLIMIT_AS, &as);
    getrlimit(RLIMIT_CPU, &cpu);
    getrlimit(RLIMIT_CORE, &core);
    snprintf(version, sizeof version, "%s|%d|%d|%lu,%lu|%lu,%lu|%lu,%lu", cwd, nice(0),
             sched_getscheduler(0) == SCHED_IDLE, (unsigned long)as.rlim_cur, (unsigned long)as.rlim_max,
             (unsigned long)cpu.rlim_cur, (unsigned long)cpu.rlim_max, (unsigned long)core.rlim_cur,
             (unsigned long)core.rlim_max);
    memset(info, 0, sizeof *info);
    info->name = "made-up";
    info->version = version;
    info->extensions = "gb";
}

void retro_get_system_av_info(struct av_info *av)
{
    memset(av, 0, sizeof *av);
    av->w = av->max_w = W;
    av->h = av->max_h = H;
    av->fps = 60;
    av->rate = 48000;
}

bool retro_load_game(const struct game_info *game)
{
    char word[16] = "";
    sscanf(game->data, "%15[a-z]", word);
#define IS(w) (!strcmp(word, w))
    if (IS("crash"))
        *(volatile int *)16 = 1;
    for (volatile unsigned n = 0; IS("spin"); n++)
        ;
    if (IS("eat")) {
        char *p = malloc(512u << 20);
        if (!p)
            abort();
        for (size_t i = 0; i < 512u << 20; i += 4096)
            p[i] = 1;
        free(p);
    }
    if (IS("sleep"))
        sleep(60);
    if (IS("slow"))
        usleep(300000);
    if (IS("quit"))
        _exit(0);
    if (IS("chatter"))
        (void)!write(1, "core chatter\n", 13);
    big = IS("big");
    return !IS("refuse");
}

void retro_run(void)
{
    t++;
    for (int y = 0; y < H; y++)
        for (int x = 0; x < W; x++)
            frame[y * W + x] = y > 50 ? 0x30A030 : 0x101020;
    for (int y = 20; y < 30; y++)
        for (int x = 0; x < 10; x++)
            frame[y * W + (t / 2 + x) % W] = 0xE04040;
    video(frame, W, H, W * sizeof *frame);
}

size_t retro_serialize_size(void) { return big ? 16u << 20 : sizeof t; }

bool retro_serialize(void *data, size_t size)
{
    memset(data, 0, size);
    memcpy(data, &t, sizeof t);
    return true;
}

bool retro_unserialize(const void *data, size_t size)
{
    (void)size;
    memcpy(&t, data, sizeof t);
    return true;
}
