/* A thin layer over OpenSSL 3 (libcrypto's EVP interfaces) with 64-bit lengths and
 * `uint8_t` buffers, so the PG declarations need no OpenSSL types. Every function checks
 * its buffer sizes and returns a negative code instead of writing out of bounds:
 *   -1 bad argument (unknown algorithm, wrong key/nonce/output size, input too long)
 *   -2 OpenSSL reported an error
 * An empty PG array may arrive as a null pointer, so every input goes through `nz`. */
#include <stdint.h>
#include <limits.h>
#include <string.h>
#include <openssl/crypto.h>
#include <openssl/evp.h>
#include <openssl/params.h>
#include <openssl/rand.h>
#include <openssl/opensslv.h>

static const unsigned char pgc_empty[1] = {0};
static const unsigned char *nz(const uint8_t *p) { return p ? p : pgc_empty; }

/* Feed `n` bytes to a digest in pieces that fit OpenSSL's size_t/int parameters. */
static int digest_update(EVP_MD_CTX *ctx, const uint8_t *in, int64_t n) {
    const unsigned char *p = nz(in);
    while (n > 0) {
        size_t k = n > (1 << 30) ? (size_t)(1 << 30) : (size_t)n;
        if (EVP_DigestUpdate(ctx, p, k) != 1) return 0;
        p += k;
        n -= (int64_t)k;
    }
    return 1;
}

/* The digest size of algorithm `name` ("SHA256", "SHA512", "SHA1", "MD5"), or -1. */
int64_t pgc_digest_size(const char *name) {
    EVP_MD *md = EVP_MD_fetch(NULL, name, NULL);
    if (!md) return -1;
    int64_t n = EVP_MD_get_size(md);
    EVP_MD_free(md);
    return n;
}

/* Hash `in` with algorithm `name` into `out`: the digest length, or a negative code. */
int64_t pgc_digest(const char *name, const uint8_t *in, int64_t n, uint8_t *out, int64_t cap) {
    if (n < 0 || cap < 0) return -1;
    EVP_MD *md = EVP_MD_fetch(NULL, name, NULL);
    if (!md) return -1;
    if (cap < EVP_MD_get_size(md)) { EVP_MD_free(md); return -1; }
    EVP_MD_CTX *ctx = EVP_MD_CTX_new();
    unsigned int len = 0;
    int ok = ctx && EVP_DigestInit_ex2(ctx, md, NULL) == 1 && digest_update(ctx, in, n) &&
             EVP_DigestFinal_ex(ctx, out, &len) == 1;
    EVP_MD_CTX_free(ctx);
    EVP_MD_free(md);
    return ok ? (int64_t)len : -2;
}

/* HMAC of `in` under `key` with digest `name` into `out`: the MAC length, or a negative code. */
int64_t pgc_hmac(const char *name, const uint8_t *key, int64_t klen, const uint8_t *in, int64_t n,
                 uint8_t *out, int64_t cap) {
    if (klen < 0 || n < 0 || cap < 0) return -1;
    EVP_MAC *mac = EVP_MAC_fetch(NULL, "HMAC", NULL);
    if (!mac) return -2;
    EVP_MAC_CTX *ctx = EVP_MAC_CTX_new(mac);
    OSSL_PARAM params[2];
    params[0] = OSSL_PARAM_construct_utf8_string("digest", (char *)name, 0);
    params[1] = OSSL_PARAM_construct_end();
    int64_t result = -2;
    if (ctx && EVP_MAC_init(ctx, nz(key), (size_t)klen, params) == 1) {
        if ((int64_t)EVP_MAC_CTX_get_mac_size(ctx) > cap) {
            result = -1;
        } else {
            const unsigned char *p = nz(in);
            int ok = 1;
            while (ok && n > 0) {
                size_t k = n > (1 << 30) ? (size_t)(1 << 30) : (size_t)n;
                ok = EVP_MAC_update(ctx, p, k) == 1;
                p += k;
                n -= (int64_t)k;
            }
            size_t len = 0;
            if (ok && EVP_MAC_final(ctx, out, &len, (size_t)cap) == 1) result = (int64_t)len;
        }
    } else if (ctx) {
        result = -1; /* most likely an unknown digest name */
    }
    EVP_MAC_CTX_free(ctx);
    EVP_MAC_free(mac);
    return result;
}

/* Fill `out` with cryptographically secure random bytes: 0, or -2. */
int64_t pgc_random(uint8_t *out, int64_t n) {
    if (n < 0) return -1;
    while (n > 0) {
        int k = n > (1 << 30) ? (1 << 30) : (int)n;
        if (RAND_bytes(out, k) != 1) return -2;
        out += k;
        n -= k;
    }
    return 0;
}

/* AES-256-GCM. `out` receives the ciphertext followed by the 16-byte tag, so its length
 * must be exactly n + 16. Returns 0, or a negative code. */
int64_t pgc_gcm_encrypt(const uint8_t *key, int64_t klen, const uint8_t *iv, int64_t ivlen,
                        const uint8_t *aad, int64_t alen, const uint8_t *in, int64_t n,
                        uint8_t *out, int64_t cap) {
    if (klen != 32 || ivlen != 12 || alen < 0 || n < 0 || n > INT_MAX - 16 || alen > INT_MAX ||
        cap != n + 16)
        return -1;
    EVP_CIPHER_CTX *ctx = EVP_CIPHER_CTX_new();
    int len = 0, ok = ctx != NULL;
    ok = ok && EVP_EncryptInit_ex(ctx, EVP_aes_256_gcm(), NULL, NULL, NULL) == 1;
    ok = ok && EVP_CIPHER_CTX_ctrl(ctx, EVP_CTRL_GCM_SET_IVLEN, 12, NULL) == 1;
    ok = ok && EVP_EncryptInit_ex(ctx, NULL, NULL, key, iv) == 1;
    if (ok && alen > 0) ok = EVP_EncryptUpdate(ctx, NULL, &len, aad, (int)alen) == 1;
    int64_t done = 0;
    if (ok && n > 0) {
        ok = EVP_EncryptUpdate(ctx, out, &len, in, (int)n) == 1;
        done = len;
    }
    if (ok) {
        ok = done <= n && EVP_EncryptFinal_ex(ctx, out + done, &len) == 1;
        done += len;
    }
    ok = ok && done == n && EVP_CIPHER_CTX_ctrl(ctx, EVP_CTRL_GCM_GET_TAG, 16, out + n) == 1;
    EVP_CIPHER_CTX_free(ctx);
    if (!ok) memset(out, 0, (size_t)cap);
    return ok ? 0 : -2;
}

/* The inverse of pgc_gcm_encrypt: `in` is ciphertext followed by the tag, `out` must be
 * n - 16 bytes. Returns 0, -3 if the tag does not match (the data or key is wrong), or
 * another negative code. On failure `out` is zeroed, so no unauthenticated plaintext leaks. */
int64_t pgc_gcm_decrypt(const uint8_t *key, int64_t klen, const uint8_t *iv, int64_t ivlen,
                        const uint8_t *aad, int64_t alen, const uint8_t *in, int64_t n,
                        uint8_t *out, int64_t cap) {
    if (klen != 32 || ivlen != 12 || alen < 0 || alen > INT_MAX || n < 16 || n > INT_MAX ||
        cap != n - 16)
        return -1;
    int64_t m = n - 16;
    unsigned char tag[16], spare[16];
    if (!out) out = spare; /* cap == 0: nothing is written, but OpenSSL wants a pointer */
    memcpy(tag, in + m, 16);
    EVP_CIPHER_CTX *ctx = EVP_CIPHER_CTX_new();
    int len = 0, ok = ctx != NULL;
    ok = ok && EVP_DecryptInit_ex(ctx, EVP_aes_256_gcm(), NULL, NULL, NULL) == 1;
    ok = ok && EVP_CIPHER_CTX_ctrl(ctx, EVP_CTRL_GCM_SET_IVLEN, 12, NULL) == 1;
    ok = ok && EVP_DecryptInit_ex(ctx, NULL, NULL, key, iv) == 1;
    if (ok && alen > 0) ok = EVP_DecryptUpdate(ctx, NULL, &len, aad, (int)alen) == 1;
    int64_t done = 0;
    if (ok && m > 0) {
        ok = EVP_DecryptUpdate(ctx, out, &len, in, (int)m) == 1;
        done = len;
    }
    ok = ok && EVP_CIPHER_CTX_ctrl(ctx, EVP_CTRL_GCM_SET_TAG, 16, tag) == 1;
    int64_t result = ok ? 0 : -2;
    if (ok) {
        if (done > m || EVP_DecryptFinal_ex(ctx, out + done, &len) != 1) result = -3;
        else if (done + len != m) result = -2;
    }
    EVP_CIPHER_CTX_free(ctx);
    if (result != 0 && cap > 0) memset(out, 0, (size_t)cap);
    OPENSSL_cleanse(tag, sizeof tag);
    return result;
}

/* PBKDF2-HMAC-SHA256 of `pass` and `salt` into all of `out`: 0, or a negative code. */
int64_t pgc_pbkdf2_sha256(const uint8_t *pass, int64_t plen, const uint8_t *salt, int64_t slen,
                          int64_t iters, uint8_t *out, int64_t n) {
    if (plen < 0 || plen > INT_MAX || slen < 0 || slen > INT_MAX || iters < 1 || iters > INT_MAX ||
        n < 1 || n > INT_MAX)
        return -1;
    int ok = PKCS5_PBKDF2_HMAC((const char *)nz(pass), (int)plen, nz(salt), (int)slen, (int)iters,
                               EVP_sha256(), (int)n, out);
    return ok == 1 ? 0 : -2;
}

/* 1 if the two buffers are equal, else 0; the time taken depends only on the lengths. */
int64_t pgc_equal(const uint8_t *a, int64_t an, const uint8_t *b, int64_t bn) {
    if (an != bn || an < 0) return 0;
    return CRYPTO_memcmp(nz(a), nz(b), (size_t)an) == 0 ? 1 : 0;
}

const char *pgc_version(void) { return OpenSSL_version(OPENSSL_VERSION); }
