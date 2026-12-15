/* A thin layer over SQLite with 64-bit integers and `void *` handles, so the PG
 * declarations need no SQLite types. */
#include <stdint.h>
#include <string.h>
#include <sqlite3.h>

int64_t pgsq_open(const char *path, void **db) {
    sqlite3 *h = 0;
    int r = sqlite3_open_v2(path, &h, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, 0);
    *db = h;
    return r;
}
int64_t pgsq_close(void *db) { return sqlite3_close_v2((sqlite3 *)db); }
const char *pgsq_errmsg(void *db) { return db ? sqlite3_errmsg((sqlite3 *)db) : "out of memory"; }
int64_t pgsq_exec(void *db, const char *sql) { return sqlite3_exec((sqlite3 *)db, sql, 0, 0, 0); }
int64_t pgsq_prepare(void *db, const char *sql, void **st) {
    sqlite3_stmt *s = 0;
    int r = sqlite3_prepare_v2((sqlite3 *)db, sql, -1, &s, 0);
    *st = s;
    return r;
}
int64_t pgsq_bind_null(void *st, int64_t i) { return sqlite3_bind_null((sqlite3_stmt *)st, (int)i); }
int64_t pgsq_bind_int(void *st, int64_t i, int64_t v) { return sqlite3_bind_int64((sqlite3_stmt *)st, (int)i, v); }
int64_t pgsq_bind_float(void *st, int64_t i, double v) { return sqlite3_bind_double((sqlite3_stmt *)st, (int)i, v); }
/* text with its length: a PG string may hold U+0000 */
int64_t pgsq_bind_text(void *st, int64_t i, const uint8_t *v, int64_t n) {
    return sqlite3_bind_text64((sqlite3_stmt *)st, (int)i, n ? (const char *)v : "", (sqlite3_uint64)n,
                               SQLITE_TRANSIENT, SQLITE_UTF8);
}
int64_t pgsq_param_count(void *st) { return sqlite3_bind_parameter_count((sqlite3_stmt *)st); }
int64_t pgsq_step(void *st) { return sqlite3_step((sqlite3_stmt *)st); }
int64_t pgsq_column_count(void *st) { return sqlite3_column_count((sqlite3_stmt *)st); }
int64_t pgsq_column_type(void *st, int64_t i) { return sqlite3_column_type((sqlite3_stmt *)st, (int)i); }
int64_t pgsq_column_int(void *st, int64_t i) { return sqlite3_column_int64((sqlite3_stmt *)st, (int)i); }
double pgsq_column_float(void *st, int64_t i) { return sqlite3_column_double((sqlite3_stmt *)st, (int)i); }
/* a text column's length in bytes, then its bytes (NUL included) */
int64_t pgsq_column_bytes(void *st, int64_t i) {
    sqlite3_column_text((sqlite3_stmt *)st, (int)i);
    return sqlite3_column_bytes((sqlite3_stmt *)st, (int)i);
}
void pgsq_column_copy(void *st, int64_t i, uint8_t *buf, int64_t n) {
    const unsigned char *t = sqlite3_column_text((sqlite3_stmt *)st, (int)i);
    if (t && n > 0) memcpy(buf, t, (size_t)n);
}
const char *pgsq_column_name(void *st, int64_t i) {
    const char *n = sqlite3_column_name((sqlite3_stmt *)st, (int)i);
    return n ? n : "";
}
int64_t pgsq_finalize(void *st) { return sqlite3_finalize((sqlite3_stmt *)st); }
int64_t pgsq_changes(void *db) { return sqlite3_changes((sqlite3 *)db); }
int64_t pgsq_last_rowid(void *db) { return sqlite3_last_insert_rowid((sqlite3 *)db); }
const char *pgsq_version(void) { return sqlite3_libversion(); }
