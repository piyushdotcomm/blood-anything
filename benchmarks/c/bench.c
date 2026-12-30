#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>

/* One program, four modes: hello | int | float | string. */

static int64_t int_loop(void) {
    int64_t acc = 0;
    for (int64_t i = 0; i < 50000000LL; i++) {
        acc = (acc * 31 + i) % 1000000007LL;
    }
    return acc;
}

static int64_t float_loop(void) {
    double sum = 0.0;
    for (int64_t i = 0; i < 100000000LL; i++) {
        double denom = (double)(2 * i + 1);
        if (i % 2 == 0) sum += 1.0 / denom;
        else sum -= 1.0 / denom;
    }
    return (int64_t)(sum * 1000000.0);
}

static int64_t string_scan(void) {
    const char *pattern = "the quick brown fox jumps over the lazy dog. ";
    size_t plen = strlen(pattern);
    size_t reps = 23302;
    size_t len = plen * reps;
    char *text = (char *)malloc(len + 1);
    for (size_t r = 0; r < reps; r++) memcpy(text + r * plen, pattern, plen);
    text[len] = 0;
    int64_t count = 0;
    for (int pass = 0; pass < 50; pass++) {
        for (size_t i = 0; i < len; i++) {
            if (text[i] == 'e') count++;
        }
    }
    free(text);
    return count;
}

int main(int argc, char **argv) {
    const char *mode = argc > 1 ? argv[1] : "hello";
    if (strcmp(mode, "int") == 0) printf("%lld\n", (long long)int_loop());
    else if (strcmp(mode, "float") == 0) printf("%lld\n", (long long)float_loop());
    else if (strcmp(mode, "string") == 0) printf("%lld\n", (long long)string_scan());
    else printf("hello\n");
    return 0;
}
