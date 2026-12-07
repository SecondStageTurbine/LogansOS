// SPDX-License-Identifier: MPL-2.0
// The host side of measure.sh: runs the probe on a 1 MiB stack filled with a
// marker byte and reports the deepest byte overwritten.
#define _GNU_SOURCE
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int probe(const unsigned char*, size_t, const unsigned char*, size_t, const unsigned char*, size_t, const unsigned char*, size_t, size_t);
void *ext_alloc(size_t size, size_t align) { void *p = 0; if (posix_memalign(&p, align < 16 ? 16 : align, size ? size : 1)) return 0; return p; }
void ext_free(void *p) { free(p); }
static unsigned char *rd(const char *n, size_t *len) { FILE *f = fopen(n, "rb"); if (!f) { perror(n); exit(2); } fseek(f, 0, SEEK_END); *len = ftell(f); rewind(f); unsigned char *b = malloc(*len); if (fread(b, 1, *len, f) != *len) exit(2); fclose(f); return b; }
#define STACK (1u << 20)
static unsigned char *stk; static int rc;
static unsigned char *a, *b, *c, *d; static size_t al, bl, cl, dl;
static void *run(void *x) { (void)x; rc = probe(a, al, b, bl, c, cl, d, dl, (size_t)stk); return 0; }
int main(int argc, char **argv) {
  char p[512]; const char *dir = argv[1];
  snprintf(p, sizeof p, "%s/root_v1.bin", dir); a = rd(p, &al);
  snprintf(p, sizeof p, "%s/rotation_v2.bin", dir); b = rd(p, &bl);
  snprintf(p, sizeof p, "%s/release.bin", dir); c = rd(p, &cl);
  snprintf(p, sizeof p, "%s/kernel.bin", dir); d = rd(p, &dl);
  if (posix_memalign((void **)&stk, 4096, STACK)) return 2;
  memset(stk, 0xA5, STACK);
  pthread_attr_t at; pthread_attr_init(&at); pthread_attr_setstack(&at, stk, STACK);
  pthread_t t; pthread_create(&t, &at, run, 0); pthread_join(t, 0);
  size_t untouched = 0; while (untouched < STACK && stk[untouched] == 0xA5) untouched++;
  printf("%s rc=%d stack_used=%zu bytes (%.1f KiB)\n", argv[2], rc, (size_t)STACK - untouched, (STACK - untouched) / 1024.0);
  return rc;
}
