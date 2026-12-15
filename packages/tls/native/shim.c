/* A thin blocking TLS client over OpenSSL 3 and POSIX sockets, with 64-bit integers,
 * `uint8_t` buffers and an opaque `void *` connection, so the PG declarations need no
 * OpenSSL or socket types. Certificates are verified against the system trust store (or
 * a given CA file) and the host name (or IP address); TLS 1.2 is the oldest version
 * accepted. On failure the functions return -1 and write an explanation, NUL-terminated
 * and truncated to fit, into the caller's `err` buffer.
 *
 * The socket is driven through a small custom BIO that calls send() with MSG_NOSIGNAL,
 * so a peer that closes early gives an error instead of killing the process with
 * SIGPIPE, and that reports a timeout as an error rather than as "try again". */
#define _POSIX_C_SOURCE 200809L
#define _DEFAULT_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <errno.h>
#include <stdlib.h>
#include <unistd.h>
#include <fcntl.h>
#include <poll.h>
#include <netdb.h>
#include <sys/types.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <netinet/in.h>
#include <arpa/inet.h>
#include <openssl/ssl.h>
#include <openssl/err.h>
#include <openssl/x509v3.h>

#ifndef MSG_NOSIGNAL
#define MSG_NOSIGNAL 0
#endif

#define SAY(...) ((err && errcap > 0) ? (void)snprintf((char *)err, (size_t)errcap, __VA_ARGS__) : (void)0)

typedef struct {
    SSL_CTX *ctx;
    SSL *ssl;
    int fd;
    int timed_out; /* set by the BIO when a read or write hit the socket timeout */
    int sys_errno; /* the errno of the last failed send or recv */
    int eof;       /* recv returned 0: the peer closed its side */
} pgtls_conn;

/* ---- a socket BIO that never raises SIGPIPE -------------------------------------- */

static int sock_write(BIO *b, const char *data, int n) {
    pgtls_conn *c = BIO_get_data(b);
    BIO_clear_retry_flags(b);
    for (;;) {
        ssize_t r = send(c->fd, data, (size_t)n, MSG_NOSIGNAL);
        if (r >= 0) return (int)r;
        if (errno == EINTR) continue;
        c->sys_errno = errno;
        if (errno == EAGAIN || errno == EWOULDBLOCK) c->timed_out = 1;
        return -1;
    }
}

static int sock_read(BIO *b, char *data, int n) {
    pgtls_conn *c = BIO_get_data(b);
    BIO_clear_retry_flags(b);
    for (;;) {
        ssize_t r = recv(c->fd, data, (size_t)n, 0);
        if (r == 0) c->eof = 1;
        if (r >= 0) return (int)r;
        if (errno == EINTR) continue;
        c->sys_errno = errno;
        if (errno == EAGAIN || errno == EWOULDBLOCK) c->timed_out = 1;
        return -1;
    }
}

static int sock_puts(BIO *b, const char *s) { return sock_write(b, s, (int)strlen(s)); }

static long sock_ctrl(BIO *b, int cmd, long num, void *ptr) {
    (void)num; (void)ptr;
    pgtls_conn *c = BIO_get_data(b);
    if (cmd == BIO_CTRL_FLUSH) return 1;
    /* OpenSSL asks this to tell a closed connection from a failed read. */
    if (cmd == BIO_CTRL_EOF) return c && c->eof ? 1 : 0;
    return 0;
}

static BIO_METHOD *sock_method(void) {
    static BIO_METHOD *m = NULL; /* built once; a benign race only leaks one copy */
    if (!m) {
        BIO_METHOD *n = BIO_meth_new(BIO_get_new_index() | BIO_TYPE_SOURCE_SINK, "pg socket");
        if (!n) return NULL;
        BIO_meth_set_write(n, sock_write);
        BIO_meth_set_read(n, sock_read);
        BIO_meth_set_puts(n, sock_puts);
        BIO_meth_set_ctrl(n, sock_ctrl);
        m = n;
    }
    return m;
}

/* ---- errors ------------------------------------------------------------------------ */

/* The text of OpenSSL's most recent queued error (or `fallback`), clearing the queue. */
static void ssl_reason(char *buf, size_t cap, const char *fallback) {
    unsigned long e = ERR_peek_last_error();
    if (e) ERR_error_string_n(e, buf, cap);
    else snprintf(buf, cap, "%s", fallback);
    ERR_clear_error();
}

static void io_reason(pgtls_conn *c, char *buf, size_t cap, const char *what) {
    if (c->timed_out) snprintf(buf, cap, "%s: timed out", what);
    else if (c->sys_errno) snprintf(buf, cap, "%s: %s", what, strerror(c->sys_errno));
    else {
        char r[256];
        ssl_reason(r, sizeof r, "connection failed");
        snprintf(buf, cap, "%s: %s", what, r);
    }
}

static void conn_free(pgtls_conn *c) {
    if (!c) return;
    if (c->ssl) SSL_free(c->ssl); /* also frees the BIO */
    if (c->ctx) SSL_CTX_free(c->ctx);
    if (c->fd >= 0) close(c->fd);
    free(c);
}

/* ---- connecting -------------------------------------------------------------------- */

static int connect_timeout(int fd, const struct sockaddr *sa, socklen_t len, int ms) {
    int flags = fcntl(fd, F_GETFL, 0);
    if (flags < 0 || fcntl(fd, F_SETFL, flags | O_NONBLOCK) < 0) return errno ? errno : EINVAL;
    int r = connect(fd, sa, len);
    int e = 0;
    if (r < 0) {
        if (errno != EINPROGRESS) return errno;
        struct pollfd p = {fd, POLLOUT, 0};
        do r = poll(&p, 1, ms); while (r < 0 && errno == EINTR);
        if (r == 0) return ETIMEDOUT;
        if (r < 0) return errno;
        socklen_t el = sizeof e;
        if (getsockopt(fd, SOL_SOCKET, SO_ERROR, &e, &el) < 0) return errno;
        if (e) return e;
    }
    if (fcntl(fd, F_SETFL, flags) < 0) return errno;
    return 0;
}

static int open_socket(const char *host, int64_t port, int ms, char *why, size_t cap) {
    struct addrinfo hints, *res = NULL;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    char ps[16];
    snprintf(ps, sizeof ps, "%d", (int)port);
    int g = getaddrinfo(host, ps, &hints, &res);
    if (g != 0) {
        snprintf(why, cap, "cannot resolve %s: %s", host, gai_strerror(g));
        return -1;
    }
    int fd = -1, last = 0;
    for (struct addrinfo *a = res; a; a = a->ai_next) {
        fd = socket(a->ai_family, a->ai_socktype, a->ai_protocol);
        if (fd < 0) { last = errno; continue; }
        last = connect_timeout(fd, a->ai_addr, a->ai_addrlen, ms);
        if (last == 0) break;
        close(fd);
        fd = -1;
    }
    freeaddrinfo(res);
    if (fd < 0) {
        snprintf(why, cap, "cannot connect to %s:%d: %s", host, (int)port, strerror(last ? last : ECONNREFUSED));
        return -1;
    }
    struct timeval tv = {ms / 1000, (ms % 1000) * 1000};
    setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof tv);
    setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof tv);
    return fd;
}

static int is_ip_literal(const char *host) {
    unsigned char buf[sizeof(struct in6_addr)];
    return inet_pton(AF_INET, host, buf) == 1 || inet_pton(AF_INET6, host, buf) == 1;
}

/* Open a verified TLS connection to host:port. `ca_file` is a PEM bundle to trust instead
 * of the system store, or "" for the system store. Returns 0 with the connection in
 * *out, or -1. */
int64_t pgtls_connect(const char *host, int64_t port, const char *ca_file, int64_t timeout_ms,
                      void **out, uint8_t *err, int64_t errcap) {
    *out = NULL;
    if (!host || !host[0] || port < 1 || port > 65535) {
        SAY("bad host or port");
        return -1;
    }
    int ms = timeout_ms < 1 ? 1 : timeout_ms > 3600000 ? 3600000 : (int)timeout_ms;
    char why[512];
    pgtls_conn *c = calloc(1, sizeof *c);
    if (!c) { SAY("out of memory"); return -1; }
    c->fd = -1;
    ERR_clear_error();

    c->ctx = SSL_CTX_new(TLS_client_method());
    if (!c->ctx) { ssl_reason(why, sizeof why, "cannot create a TLS context"); goto fail; }
    SSL_CTX_set_min_proto_version(c->ctx, TLS1_2_VERSION);
    SSL_CTX_set_verify(c->ctx, SSL_VERIFY_PEER, NULL);
    SSL_CTX_set_options(c->ctx, SSL_OP_IGNORE_UNEXPECTED_EOF);
    if (ca_file && ca_file[0]) {
        FILE *f = fopen(ca_file, "r");
        if (!f) {
            snprintf(why, sizeof why, "cannot open CA file %s: %s", ca_file, strerror(errno));
            goto fail;
        }
        fclose(f);
        if (SSL_CTX_load_verify_locations(c->ctx, ca_file, NULL) != 1) {
            char r[256];
            ssl_reason(r, sizeof r, "unreadable");
            snprintf(why, sizeof why, "cannot load CA file %s: %s", ca_file, r);
            goto fail;
        }
    } else if (SSL_CTX_set_default_verify_paths(c->ctx) != 1) {
        ssl_reason(why, sizeof why, "cannot load the system trust store");
        goto fail;
    }

    c->fd = open_socket(host, port, ms, why, sizeof why);
    if (c->fd < 0) goto fail;

    c->ssl = SSL_new(c->ctx);
    BIO_METHOD *m = sock_method();
    BIO *bio = m ? BIO_new(m) : NULL;
    if (!c->ssl || !bio) {
        if (bio) BIO_free(bio);
        ssl_reason(why, sizeof why, "cannot create a TLS session");
        goto fail;
    }
    BIO_set_data(bio, c);
    BIO_set_init(bio, 1);
    SSL_set_bio(c->ssl, bio, bio);

    int ok;
    if (is_ip_literal(host)) {
        /* No SNI for addresses (RFC 6066); the certificate must name the IP. */
        ok = X509_VERIFY_PARAM_set1_ip_asc(SSL_get0_param(c->ssl), host) == 1;
    } else {
        ok = SSL_set_tlsext_host_name(c->ssl, host) == 1 && SSL_set1_host(c->ssl, host) == 1;
    }
    if (!ok) { ssl_reason(why, sizeof why, "cannot set the expected host name"); goto fail; }

    if (SSL_connect(c->ssl) != 1) {
        long v = SSL_get_verify_result(c->ssl);
        if (v != X509_V_OK) {
            snprintf(why, sizeof why, "certificate verification failed for %s: %s", host,
                     X509_verify_cert_error_string(v));
            ERR_clear_error();
        } else {
            io_reason(c, why, sizeof why, "TLS handshake failed");
        }
        goto fail;
    }
    /* SSL_VERIFY_PEER already fails the handshake; this guards against a future change. */
    if (SSL_get_verify_result(c->ssl) != X509_V_OK || !SSL_get0_peer_certificate(c->ssl)) {
        snprintf(why, sizeof why, "the server's certificate was not verified");
        goto fail;
    }
    *out = c;
    return 0;
fail:
    SAY("%s", why);
    conn_free(c);
    return -1;
}

/* Send all of `data`: 0, or -1. */
int64_t pgtls_write(void *conn, const uint8_t *data, int64_t n, uint8_t *err, int64_t errcap) {
    pgtls_conn *c = conn;
    if (!c || !c->ssl || n < 0) { SAY("connection is closed"); return -1; }
    while (n > 0) {
        size_t done = 0;
        size_t k = n > (1 << 30) ? (size_t)(1 << 30) : (size_t)n;
        if (SSL_write_ex(c->ssl, data, k, &done) != 1) {
            char why[512];
            io_reason(c, why, sizeof why, "TLS write failed");
            SAY("%s", why);
            return -1;
        }
        data += done;
        n -= (int64_t)done;
    }
    return 0;
}

/* Read up to `cap` bytes into `buf`: the count, 0 at the end of the stream, or -1. */
int64_t pgtls_read(void *conn, uint8_t *buf, int64_t cap, uint8_t *err, int64_t errcap) {
    pgtls_conn *c = conn;
    if (!c || !c->ssl || !buf || cap <= 0) { SAY("connection is closed"); return -1; }
    size_t got = 0;
    size_t k = cap > (1 << 30) ? (size_t)(1 << 30) : (size_t)cap;
    if (SSL_read_ex(c->ssl, buf, k, &got) == 1) return (int64_t)got;
    int e = SSL_get_error(c->ssl, 0);
    if (e == SSL_ERROR_ZERO_RETURN) { ERR_clear_error(); return 0; }
    char why[512];
    io_reason(c, why, sizeof why, "TLS read failed");
    SAY("%s", why);
    return -1;
}

/* Close the connection (sending close_notify if possible) and free it. */
void pgtls_close(void *conn) {
    pgtls_conn *c = conn;
    if (!c) return;
    if (c->ssl && !c->timed_out) SSL_shutdown(c->ssl);
    ERR_clear_error();
    conn_free(c);
}

const char *pgtls_version(void) { return OpenSSL_version(OPENSSL_VERSION); }
