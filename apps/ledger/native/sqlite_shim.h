/* What `pg bindgen sqlite3.h` cannot bind: text columns (`const unsigned char *`) and
   text parameters (a destructor callback, here SQLITE_TRANSIENT). */
#include <stdint.h>
const char *pg_sqlite_column_text(void *stmt, int64_t col);
int64_t pg_sqlite_bind_text(void *stmt, int64_t idx, const char *text);
