#include <sqlite3.h>
#include "sqlite_text.h"
const char *pg_sqlite_column_text(void *stmt, int64_t col) {
    const unsigned char *t = sqlite3_column_text((sqlite3_stmt *)stmt, (int)col);
    return t ? (const char *)t : "";
}
int64_t pg_sqlite_bind_text(void *stmt, int64_t idx, const char *text) {
    return sqlite3_bind_text((sqlite3_stmt *)stmt, (int)idx, text, -1, SQLITE_TRANSIENT);
}
