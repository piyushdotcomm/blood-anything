#include <stdbool.h>
#include <string.h>

double twice(double n) { return n * 2.0; }

double clamp(double n, double lo, double hi) {
    if (n < lo) return lo;
    if (n > hi) return hi;
    return n;
}

bool is_blank(const char *text) {
    for (const char *p = text; *p; p++) {
        if (*p != ' ' && *p != '\t' && *p != '\n' && *p != '\r') {
            return false;
        }
    }
    return true;
}

long long text_length(const char *text) {
    return (long long)strlen(text);
}
