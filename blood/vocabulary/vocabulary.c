// Puts the prepared vocabulary into the program. See make_vocabulary.py.
#include <stddef.h>
#include <stdint.h>
#include <string.h>

__asm__(
    ".section .rodata\n"
    ".balign 16\n"
    "saccade_vocabulary_start:\n"
    ".incbin \"o200k_base.bin\"\n"
    "saccade_vocabulary_end:\n"
    ".byte 0\n"
    ".text\n");

extern const uint8_t saccade_vocabulary_start[] __attribute__((visibility("hidden")));
extern const uint8_t saccade_vocabulary_end[] __attribute__((visibility("hidden")));

uint64_t saccade_vocabulary_size(void) {
    return (uint64_t)(saccade_vocabulary_end - saccade_vocabulary_start);
}

// Copies as much as fits.
void saccade_vocabulary_copy(uint8_t *out, size_t length) {
    size_t size = (size_t)saccade_vocabulary_size();
    memcpy(out, saccade_vocabulary_start, length < size ? length : size);
}
