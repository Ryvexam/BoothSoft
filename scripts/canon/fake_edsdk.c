// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Dôm'Booth and the BoothSoft contributors. See LICENSE (Exhibits A and B) and NOTICE.
//
// Development only: a stand-in for Canon's kit, to exercise src/canon/ on Linux without a
// camera. It is written from the public reference and proves nothing about a real camera.
//
//   gcc -shared -fPIC -o /tmp/libEDSDK.so scripts/canon/fake_edsdk.c
//   BOOTHSOFT_EDSDK=/tmp/libEDSDK.so FAKE_EDSDK_IMAGES=/tmp/images FAKE_EDSDK_MODE=3 boothsoft
//
// FAKE_EDSDK_IMAGES holds live-<blur>.jpg and zoom-<blur>.jpg (blur 0..9), the same with a
// "b" before .jpg and slightly different pixels (BoothSoft reconnects a frozen live view), and photo.jpg.
// The lens is sharp at position 60 of 0..120. Writes and commands go to stderr.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define OK 0
#define UNAVAILABLE 0x50
#define EXPORT __attribute__((visibility("default"))) uint32_t
typedef void *Ref;
typedef uint32_t (*Handler)(uint32_t, Ref, void *);
typedef struct { uint8_t *data; uint64_t size; } Stream;
typedef struct { int32_t form, access, count, values[128]; } Desc;
typedef struct { uint32_t id, value; } Prop;

static int camera, item, lens = 100, turn;
static Handler on_object;
static void *object_context;
static Prop props[] = {{0x8, 0xFFFFFFFF}, {0xB, 0}, {0x100, 0}, {0x106, 0}, {0x114, 0x81}, {0x400, 3}, {0x402, 0x58}, {0x403, 3},
                       {0x405, 0x30}, {0x406, 0x68}, {0x407, 0}, {0x500, 0}, {0x501, 0}, {0x507, 1}, {0x50E, 2}};
static uint32_t *prop(uint32_t id) {
    for (unsigned i = 0; i < sizeof props / sizeof *props; i++) if (props[i].id == id) return &props[i].value;
    return NULL;
}
static uint32_t load(const char *name, Stream *out) {
    char path[512];
    snprintf(path, sizeof path, "%s/%s", getenv("FAKE_EDSDK_IMAGES") ? getenv("FAKE_EDSDK_IMAGES") : ".", name);
    FILE *f = fopen(path, "rb");
    if (!f) return 0xA102;
    fseek(f, 0, SEEK_END); out->size = ftell(f); rewind(f);
    out->data = realloc(out->data, out->size + 8);
    size_t n = fread(out->data, 1, out->size, f); fclose(f);
    return n == out->size ? OK : 0xA102;
}
EXPORT EdsInitializeSDK(void) { if (getenv("FAKE_EDSDK_MODE")) *prop(0x400) = atoi(getenv("FAKE_EDSDK_MODE")); return OK; }
EXPORT EdsTerminateSDK(void) { return OK; }
EXPORT EdsGetEvent(void) { return OK; }
EXPORT EdsRelease(Ref r) { (void)r; return OK; }
EXPORT EdsGetCameraList(Ref *out) { *out = &camera; return OK; }
EXPORT EdsGetChildCount(Ref l, uint32_t *n) { (void)l; *n = 1; return OK; }
EXPORT EdsGetChildAtIndex(Ref l, int32_t i, Ref *out) { (void)l; if (i) return 0x80; *out = &camera; return OK; }
EXPORT EdsGetDeviceInfo(Ref c, char *info) { (void)c; memset(info, 0, 520); strcpy(info + 256, "Canon EOS (fake)"); return OK; }
EXPORT EdsOpenSession(Ref c) { (void)c; return OK; }
EXPORT EdsCloseSession(Ref c) { (void)c; return OK; }
EXPORT EdsGetPropertySize(Ref c, uint32_t id, int32_t p, uint32_t *type, uint32_t *size) { (void)c; (void)p; *type = 2; *size = 32; return id == 2 ? OK : UNAVAILABLE; }
EXPORT EdsGetPropertyData(Ref c, uint32_t id, int32_t p, uint32_t size, void *out) {
    (void)c; (void)p;
    if (id == 2) { memset(out, 0, size); strcpy(out, "Canon EOS (fake)"); return OK; }
    uint32_t *v = prop(id);
    if (!v) return UNAVAILABLE;
    memcpy(out, v, 4); return OK;
}
static int32_t thirds(int32_t *out, int32_t from, int32_t to) {
    int32_t n = 0;
    for (int32_t c = from; c <= to; c++) if (c % 8 == 0 || c % 8 == 3 || c % 8 == 5) out[n++] = c;
    return n;
}
EXPORT EdsGetPropertyDesc(Ref c, uint32_t id, Desc *d) {
    (void)c; memset(d, 0, sizeof *d);
    uint32_t mode = *prop(0x400);
    if (id == 0x402 && mode <= 3) { d->values[0] = 0; for (int i = 0; i < 7; i++) d->values[++d->count] = 0x48 + 8 * i; d->count++; }
    else if (id == 0x406 && (mode == 3 || mode == 1)) { d->count = thirds(d->values, 0x10, 0x98); }
    else if (id == 0x405 && (mode == 3 || mode == 2)) { d->count = thirds(d->values, 0x28, 0x50); }
    else if (id == 0x403) { d->count = 3; d->values[0] = 3; d->values[1] = 4; d->values[2] = 5; }
    return OK;
}
EXPORT EdsSetPropertyData(Ref c, uint32_t id, int32_t p, uint32_t size, const void *in) {
    (void)c; (void)p; (void)size;
    uint32_t value; memcpy(&value, in, 4);
    uint32_t *v = prop(id), code = v ? OK : UNAVAILABLE;
    // The magnified live view is refused in face detection, like on a real body.
    if (id == 0x507 && value > 1 && *prop(0x50E) == 2) code = 0x2C;
    if (code == OK) *v = value;
    fprintf(stderr, "EDSDK set %04X = %X -> %X\n", id, value, code);
    return code;
}
typedef struct { int32_t a, b, c; } Capacity;
EXPORT EdsSetCapacity(Ref c, Capacity k) { (void)c; (void)k; return OK; }
EXPORT EdsSetObjectEventHandler(Ref c, uint32_t e, Handler h, void *x) { (void)c; (void)e; on_object = h; object_context = x; return OK; }
EXPORT EdsSetCameraStateEventHandler(Ref c, uint32_t e, void *h, void *x) { (void)c; (void)e; (void)h; (void)x; return OK; }
EXPORT EdsSendCommand(Ref c, uint32_t command, int32_t p) {
    (void)c;
    uint32_t code = OK;
    if (command == 0x103) {
        static const int sizes[4] = {0, 1, 4, 12};
        int next = lens + (p & 0x8000 ? 1 : -1) * sizes[p & 3];
        if (next < 0 || next > 120) code = 0x8D01; else lens = next;
        fprintf(stderr, "EDSDK lens %X -> position %d (%X)\n", p, lens, code);
    } else if (command != 1) fprintf(stderr, "EDSDK command %X (%X)\n", command, p);
    if (command == 0x102 && p == 1) lens = 60;
    if (command == 4 && (p & 0xFFFF) == 3 && on_object) on_object(0x208, &item, object_context);
    return code;
}
EXPORT EdsCreateMemoryStream(uint64_t n, Ref *out) { (void)n; static Stream pool[4]; static int k; *out = &pool[k = (k + 1) % 4]; return OK; }
EXPORT EdsCreateEvfImageRef(Ref s, Ref *out) { *out = s; return OK; }
EXPORT EdsDownloadEvfImage(Ref c, Ref image) {
    (void)c; char name[64];
    int blur = abs(lens - 60) / 5;
    snprintf(name, sizeof name, "%s-%d%s.jpg", *prop(0x507) > 1 ? "zoom" : "live", blur > 9 ? 9 : blur, (turn ^= 1) ? "" : "b");
    uint32_t code = load(name, image);
    return code;
}
EXPORT EdsGetPointer(Ref s, void **out) { *out = ((Stream *)s)->data; return OK; }
EXPORT EdsGetLength(Ref s, uint64_t *out) { *out = ((Stream *)s)->size; return OK; }
EXPORT EdsGetDirectoryItemInfo(Ref i, uint64_t *info) { (void)i; *info = 1 << 20; return OK; }
EXPORT EdsDownload(Ref i, uint64_t n, Ref s) { (void)i; (void)n; return load("photo.jpg", s); }
EXPORT EdsDownloadComplete(Ref i) { (void)i; return OK; }
EXPORT EdsDownloadCancel(Ref i) { (void)i; return OK; }
