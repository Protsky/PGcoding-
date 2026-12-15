/* Header for repro/04_bindgen_inout_bytes.pg */
#include <stdint.h>
int64_t fill(uint8_t *buf, int64_t len);
int64_t sum(const uint8_t *buf, int64_t len);
