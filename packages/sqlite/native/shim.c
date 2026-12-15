/* A thin layer over SQLite with 64-bit integers and `void *` handles, so the PG
 * declarations need no SQLite types. */
#include <stdint.h>
#include <string.h>
#include <stdlib.h>
#include <pthread.h>
#include <sqlite3.h>

/* A connection with a small cache of prepared statements, keyed by their SQL text:
 * preparing costs more than running a short statement. A cached statement is lent to
 * one query at a time (`busy`) and reset when it is given back. */
#define PGSQ_CACHE 32
typedef struct {
    char *sql;
    sqlite3_stmt *st;
    int busy;
    uint64_t used;
} PgsqEntry;
typedef struct {
    sqlite3 *db;
    pthread_mutex_t mu;
    uint64_t tick;
    PgsqEntry c[PGSQ_CACHE];
} PgsqDb;
#define DB(d) (((PgsqDb *)(d))->db)

int64_t pgsq_open(const char *path, void **db) {
    PgsqDb *d = calloc(1, sizeof *d);
    *db = 0;
    if (!d) return SQLITE_NOMEM;
    pthread_mutex_init(&d->mu, 0);
    int r = sqlite3_open_v2(path, &d->db, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE, 0);
    *db = d;
    return r;
}
int64_t pgsq_close(void *db) {
    PgsqDb *d = db;
    if (!d) return 0;
    for (int i = 0; i < PGSQ_CACHE; i++)
        if (d->c[i].st) {
            sqlite3_finalize(d->c[i].st);
            free(d->c[i].sql);
        }
    int r = sqlite3_close_v2(d->db);
    pthread_mutex_destroy(&d->mu);
    free(d);
    return r;
}
const char *pgsq_errmsg(void *db) { return db && DB(db) ? sqlite3_errmsg(DB(db)) : "out of memory"; }
int64_t pgsq_errcode(void *db) { return db && DB(db) ? sqlite3_extended_errcode(DB(db)) : SQLITE_NOMEM; }
int64_t pgsq_busy_timeout(void *db, int64_t ms) { return sqlite3_busy_timeout(DB(db), (int)ms); }
int64_t pgsq_exec(void *db, const char *sql) { return sqlite3_exec(DB(db), sql, 0, 0, 0); }
int64_t pgsq_prepare(void *db, const char *sql, void **st) {
    PgsqDb *d = db;
    pthread_mutex_lock(&d->mu);
    int free_slot = -1, old = -1;
    for (int i = 0; i < PGSQ_CACHE; i++) {
        PgsqEntry *e = &d->c[i];
        if (!e->st) {
            if (free_slot < 0) free_slot = i;
        } else if (!e->busy) {
            if (strcmp(e->sql, sql) == 0) {
                e->busy = 1;
                e->used = ++d->tick;
                *st = e->st;
                pthread_mutex_unlock(&d->mu);
                return 0;
            }
            if (old < 0 || e->used < d->c[old].used) old = i;
        }
    }
    pthread_mutex_unlock(&d->mu);
    sqlite3_stmt *s = 0;
    int r = sqlite3_prepare_v2(d->db, sql, -1, &s, 0);
    *st = s;
    /* only single statements are cached: `prepare` ignores text after the first */
    if (r != 0 || !s || strlen(sqlite3_sql(s)) != strlen(sql)) return r;
    char *copy = strdup(sql);
    if (!copy) return r;
    pthread_mutex_lock(&d->mu);
    int slot = free_slot >= 0 && !d->c[free_slot].st ? free_slot : -1;
    if (slot < 0)
        for (int i = 0; i < PGSQ_CACHE && slot < 0; i++)
            if (!d->c[i].st) slot = i;
    if (slot < 0 && old >= 0 && d->c[old].st && !d->c[old].busy) {
        sqlite3_finalize(d->c[old].st);
        free(d->c[old].sql);
        slot = old;
    }
    if (slot >= 0) {
        d->c[slot] = (PgsqEntry){copy, s, 1, ++d->tick};
        copy = 0;
    }
    pthread_mutex_unlock(&d->mu);
    free(copy);
    return r;
}
/* give a statement back: a cached one is reset for the next use, any other finalized */
int64_t pgsq_finalize(void *db, void *st) {
    PgsqDb *d = db;
    pthread_mutex_lock(&d->mu);
    for (int i = 0; i < PGSQ_CACHE; i++)
        if (d->c[i].st == st && d->c[i].busy) {
            int r = sqlite3_reset((sqlite3_stmt *)st);
            sqlite3_clear_bindings((sqlite3_stmt *)st);
            d->c[i].busy = 0;
            pthread_mutex_unlock(&d->mu);
            return r;
        }
    pthread_mutex_unlock(&d->mu);
    return sqlite3_finalize((sqlite3_stmt *)st);
}
int64_t pgsq_bind_null(void *st, int64_t i) { return sqlite3_bind_null((sqlite3_stmt *)st, (int)i); }
int64_t pgsq_bind_int(void *st, int64_t i, int64_t v) { return sqlite3_bind_int64((sqlite3_stmt *)st, (int)i, v); }
int64_t pgsq_bind_float(void *st, int64_t i, double v) { return sqlite3_bind_double((sqlite3_stmt *)st, (int)i, v); }
/* text with its length: a PG string may hold U+0000 */
int64_t pgsq_bind_text(void *st, int64_t i, const uint8_t *v, int64_t n) {
    return sqlite3_bind_text64((sqlite3_stmt *)st, (int)i, n ? (const char *)v : "", (sqlite3_uint64)n,
                               SQLITE_TRANSIENT, SQLITE_UTF8);
}
/* bytes, stored as a BLOB (an empty one is a zero-length blob, not NULL) */
int64_t pgsq_bind_blob(void *st, int64_t i, const uint8_t *v, int64_t n) {
    return sqlite3_bind_blob64((sqlite3_stmt *)st, (int)i, n ? (const void *)v : "", (sqlite3_uint64)n,
                               SQLITE_TRANSIENT);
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
/* a blob column's length in bytes, then its bytes */
int64_t pgsq_column_blob_bytes(void *st, int64_t i) {
    sqlite3_column_blob((sqlite3_stmt *)st, (int)i);
    return sqlite3_column_bytes((sqlite3_stmt *)st, (int)i);
}
void pgsq_column_blob_copy(void *st, int64_t i, uint8_t *buf, int64_t n) {
    const void *t = sqlite3_column_blob((sqlite3_stmt *)st, (int)i);
    if (t && n > 0) memcpy(buf, t, (size_t)n);
}
const char *pgsq_column_name(void *st, int64_t i) {
    const char *n = sqlite3_column_name((sqlite3_stmt *)st, (int)i);
    return n ? n : "";
}
int64_t pgsq_changes(void *db) { return sqlite3_changes(DB(db)); }
int64_t pgsq_last_rowid(void *db) { return sqlite3_last_insert_rowid(DB(db)); }
const char *pgsq_version(void) { return sqlite3_libversion(); }
