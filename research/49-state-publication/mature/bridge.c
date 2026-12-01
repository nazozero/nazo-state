#define _GNU_SOURCE
#include "lmdb.h"
#include <stdint.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

struct db { MDB_env *env; MDB_dbi dbi; };
static void check(int rc) {
    if (rc) { fprintf(stderr, "LMDB: %s (%d)\n", mdb_strerror(rc), rc); abort(); }
}
uint64_t process_time_ns(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &t)) abort();
    return (uint64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}
struct db *db_open(const char *dir) {
    struct db *d = calloc(1, sizeof(*d));
    if (!d) abort();
    check(mdb_env_create(&d->env));
    check(mdb_env_set_mapsize(d->env, 128UL * 1024 * 1024));
    // Default synchronous data/meta protocol. No WRITEMAP, NOSYNC, or NOMETASYNC.
    check(mdb_env_open(d->env, dir, 0, 0600));
    MDB_txn *txn;
    check(mdb_txn_begin(d->env, NULL, MDB_RDONLY, &txn));
    check(mdb_dbi_open(txn, NULL, 0, &d->dbi));
    check(mdb_txn_commit(txn));
    return d;
}
void db_close(struct db *d) { mdb_env_close(d->env); free(d); }

static void key_bytes(uint64_t key, unsigned char out[8]) {
    for (unsigned i = 0; i != 8; ++i) out[i] = (unsigned char)(key >> (8 * i));
}
void db_change(struct db *d, const uint64_t keys[2], const unsigned char *a,
               const unsigned char *b, size_t size, uint64_t old[2]) {
    MDB_txn *txn;
    check(mdb_txn_begin(d->env, NULL, 0, &txn));
    for (int i = 0; i < 2; ++i) {
        unsigned char bytes[8];
        key_bytes(keys[i], bytes);
        MDB_val k = {sizeof(bytes), bytes}, v;
        int rc = mdb_get(txn, d->dbi, &k, &v);
        if (rc == MDB_NOTFOUND) old[i] = 0;
        else {
            check(rc);
            if (v.mv_size != size) abort();
            old[i] = 0;
            for (unsigned n = 0; n != 8; ++n)
                old[i] |= (uint64_t)((unsigned char *)v.mv_data)[n] << (n * 8);
        }
        const unsigned char *src = i == 0 ? a : b;
        if (src) {
            v.mv_data = (void *)src; v.mv_size = size;
            check(mdb_put(txn, d->dbi, &k, &v, 0));
        } else {
            rc = mdb_del(txn, d->dbi, &k, NULL);
            if (rc != MDB_NOTFOUND) check(rc);
        }
    }
    check(mdb_txn_commit(txn));
}
int db_matches(struct db *d, uint64_t key, const unsigned char *data, size_t size) {
    unsigned char bytes[8];
    key_bytes(key, bytes);
    MDB_txn *txn;
    MDB_val k = {sizeof(bytes), bytes}, v;
    check(mdb_txn_begin(d->env, NULL, MDB_RDONLY, &txn));
    int rc = mdb_get(txn, d->dbi, &k, &v);
    if (rc != MDB_NOTFOUND) check(rc);
    int yes = rc == MDB_NOTFOUND ? data == NULL :
        data != NULL && size == v.mv_size && memcmp(data, v.mv_data, size) == 0;
    mdb_txn_abort(txn);
    return yes;
}
