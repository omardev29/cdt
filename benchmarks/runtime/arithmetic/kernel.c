#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#define MASK UINT64_C(0xffffffff)

static uint64_t add(uint64_t a, uint64_t b) {
    uint64_t result;
    if (__builtin_add_overflow(a, b, &result)) {
        abort();
    }
    return result;
}

static uint64_t multiply(uint64_t a, uint64_t b) {
    uint64_t result;
    if (__builtin_mul_overflow(a, b, &result)) {
        abort();
    }
    return result;
}

static uint64_t checksum(uint64_t seed, uint64_t iterations) {
    uint64_t x = seed, y = seed ^ UINT64_C(0xa5a5a5a5), sum = 0, i = 0;
    while (i < iterations) {
        x = add(multiply(x, 1664525), 1013904223) & MASK;
        y = add(multiply(y ^ x, 69069), 1) & MASK;
        sum = add(sum, x ^ y) & MASK;
        i = add(i, 1);
    }
    return sum;
}

int main(void) {
#if defined(RUNTIME)
    uint64_t seed, iterations;
    if (scanf("%" SCNu64 " %" SCNu64, &seed, &iterations) != 2 ||
        seed > MASK || iterations > 1000000000) {
        return EXIT_FAILURE;
    }
#elif defined(SMALL)
    const uint64_t seed = 123456789, iterations = 384;
#else
    const uint64_t seed = 123456789, iterations = 100000000;
#endif
    printf("%" PRIu64 "\n", checksum(seed, iterations));
}
