// AArch64 glibc 2.29 changed the default versions of these libm functions.
// Keep the original ABI so a build on a newer host still works on glibc 2.28.
#define WRAP(name, params, args) \
    extern double original_##name params; \
    __asm__(".symver original_" #name "," #name "@GLIBC_2.17"); \
    __attribute__((visibility("hidden"))) double __wrap_##name params { \
        return original_##name args; \
    }
WRAP(exp, (double x), (x))
WRAP(exp2, (double x), (x))
WRAP(log, (double x), (x))
WRAP(pow, (double x, double y), (x, y))
