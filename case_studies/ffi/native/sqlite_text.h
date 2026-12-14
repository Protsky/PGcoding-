/* Two wrappers for what `pg bindgen sqlite3.h` cannot bind:
   sqlite3_column_text returns `const unsigned char *` (bound as an opaque CPtr), and
   sqlite3_bind_text takes a destructor callback. */
#include <stdint.h>
const char *pg_sqlite_column_text(void *stmt, int64_t col);
int64_t pg_sqlite_bind_text(void *stmt, int64_t idx, const char *text);
