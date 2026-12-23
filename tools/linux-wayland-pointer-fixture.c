/* Test-only persistent pointer on a newly allocated disposable Sway or Niri seat. */
#define _POSIX_C_SOURCE 200809L
#include <ctype.h>
#include <limits.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>
#include <wayland-client.h>
#include <linux/input-event-codes.h>
#include "virtual-pointer-client.h"

static struct zwlr_virtual_pointer_manager_v1 *manager;
static struct wl_seat *seat;
static unsigned managers, seats;
static bool equal_env(const char *name, const char *value) {
    const char *actual = getenv(name);
    return actual && strcmp(actual, value) == 0;
}
static bool private_directory(const char *path) {
    struct stat s;
    return lstat(path, &s) == 0 && S_ISDIR(s.st_mode) && s.st_uid == getuid() &&
        (s.st_mode & 0777) == 0700;
}
static bool guard(void) {
    const bool niri = equal_env("REFSHELF_TEST_NIRI","disposable-niri") &&
        equal_env("REFSHELF_NIRI_EXCHANGE","dnd") && equal_env("REFSHELF_WAYLAND_MODE","niri");
    const bool sway = equal_env("REFSHELF_TEST_WAYLAND","disposable-sway") &&
        equal_env("REFSHELF_TEST_DND","disposable-sway-pointer") && equal_env("REFSHELF_WAYLAND_MODE","sway");
    const char *base = getenv(niri ? "REFSHELF_NIRI_TMP" : "REFSHELF_WAYLAND_TMP");
    const char *runtime = getenv("XDG_RUNTIME_DIR");
    const char *temp = getenv("RUNNER_TEMP");
    const char *display = getenv("WAYLAND_DISPLAY");
    if (getuid() == 0 || !equal_env("CI","true") || !equal_env("GITHUB_ACTIONS","true") ||
        niri == sway || getenv("DISPLAY") ||
        getenv("WAYLAND_SOCKET") || !base || !runtime || !temp || !display) return false;
    char prefix[PATH_MAX], expected[PATH_MAX], socket[PATH_MAX];
    if (snprintf(prefix,sizeof prefix,"%s/%s",temp,niri ? "refshelf-niri." : "refshelf-wayland-sway.") >= (int)sizeof prefix ||
        strncmp(base,prefix,strlen(prefix)) || strlen(base) != strlen(prefix)+8 ||
        strspn(base+strlen(prefix),"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz") != 8 ||
        snprintf(expected,sizeof expected,"%s/runtime",base) >= (int)sizeof expected ||
        strcmp(expected,runtime) || !private_directory(base) || !private_directory(runtime) ||
        strncmp(display,"wayland-",8) || !display[8]) return false;
    for (const char *d=display+8; *d; d++) if (!isdigit((unsigned char)*d)) return false;
    if (snprintf(socket,sizeof socket,"%s/%s",runtime,display) >= (int)sizeof socket) return false;
    struct stat s;
    return lstat(socket,&s)==0 && S_ISSOCK(s.st_mode) && s.st_uid==getuid();
}
static void capabilities(void *data, struct wl_seat *s, uint32_t flags) {
    (void)data;(void)s;(void)flags;
}
static void name(void *data, struct wl_seat *s, const char *value) {
    (void)data;(void)s;(void)value;
}
static const struct wl_seat_listener seat_listener={capabilities,name};
static void global(void *data,struct wl_registry *r,uint32_t id,const char *interface,uint32_t version) {
    (void)data;(void)version;
    if (!strcmp(interface,"zwlr_virtual_pointer_manager_v1")) {
        managers++;
        if (managers==1) manager=wl_registry_bind(r,id,&zwlr_virtual_pointer_manager_v1_interface,1);
    }
    if (!strcmp(interface,"wl_seat")) {
        seats++;
        if (seats==1) {
            seat=wl_registry_bind(r,id,&wl_seat_interface,1);
            wl_seat_add_listener(seat,&seat_listener,NULL);
        }
    }
}
static void global_remove(void *data,struct wl_registry *r,uint32_t id) { (void)data;(void)r;(void)id; }
static const struct wl_registry_listener registry_listener={global,global_remove};
static uint32_t now(void) {
    struct timespec value;
    if (clock_gettime(CLOCK_MONOTONIC,&value)!=0) return 0;
    return (uint32_t)((uint64_t)value.tv_sec*1000u+(uint64_t)value.tv_nsec/1000000u);
}
int main(void) {
    if (!guard()) { fputs("Refusing non-disposable virtual pointer\n",stderr);return 1; }
    const bool niri=equal_env("REFSHELF_WAYLAND_MODE","niri");
    const unsigned width=niri?1280u:1400u, height=niri?800u:900u;
    struct wl_display *d=wl_display_connect(NULL);
    if (!d) return 2;
    struct wl_registry *r=wl_display_get_registry(d);
    wl_registry_add_listener(r,&registry_listener,NULL);
    if (wl_display_roundtrip(d)<0 || managers!=1 || seats!=1 || !manager || !seat) return 3;
    struct zwlr_virtual_pointer_v1 *p=zwlr_virtual_pointer_manager_v1_create_virtual_pointer(manager,seat);
    if (!p || wl_display_roundtrip(d)<0) return 4;
    puts("READY");fflush(stdout);
    char line[128];bool pressed=false;
    int result=0;
    while (fgets(line,sizeof line,stdin)) {
        unsigned x,y;char extra;
        if (!strcmp(line,"quit\n")) break;
        if (sscanf(line,"move %u %u %c",&x,&y,&extra)==2 && x<width && y<height)
            zwlr_virtual_pointer_v1_motion_absolute(p,now(),x,y,width,height);
        else if (!strcmp(line,"down\n") && !pressed) {
            zwlr_virtual_pointer_v1_button(p,now(),BTN_LEFT,WL_POINTER_BUTTON_STATE_PRESSED);pressed=true;
        } else if (!strcmp(line,"up\n") && pressed) {
            zwlr_virtual_pointer_v1_button(p,now(),BTN_LEFT,WL_POINTER_BUTTON_STATE_RELEASED);pressed=false;
        } else {result=5;break;}
        zwlr_virtual_pointer_v1_frame(p);
        if (wl_display_roundtrip(d)<0) {result=6;break;}
        puts("OK");fflush(stdout);
    }
    if (pressed) {
        zwlr_virtual_pointer_v1_button(p,now(),BTN_LEFT,WL_POINTER_BUTTON_STATE_RELEASED);
        zwlr_virtual_pointer_v1_frame(p);wl_display_roundtrip(d);
    }
    zwlr_virtual_pointer_v1_destroy(p);
    zwlr_virtual_pointer_manager_v1_destroy(manager);
    wl_seat_destroy(seat);wl_registry_destroy(r);wl_display_disconnect(d);
    return result;
}
