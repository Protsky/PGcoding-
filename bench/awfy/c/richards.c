/* Richards: an operating-system task scheduler (Martin Richards), after the classic C
 * version; queues are linked packets, tasks a linked list in priority order. */
#include "common.h"
enum { BUFSIZE = 3, I_IDLE = 1, I_WORK, I_HANDLERA, I_HANDLERB, I_DEVA, I_DEVB };
enum { PKTBIT = 1, WAITBIT = 2, HOLDBIT = 4 };
enum { S_RUN = 0, S_RUNPKT = 1, S_WAIT = 2, S_WAITPKT = 3, S_HOLD = 4 };
enum { K_DEV = 1000, K_WORK = 1001 };
typedef struct Packet { struct Packet *link; int64_t id, kind, a1; int64_t a2[BUFSIZE + 1]; } Packet;
typedef struct Task Task;
typedef Task *(*TaskFn)(Packet *);
struct Task { Task *link; int64_t id, pri; Packet *wkq; int64_t state; TaskFn fn; int64_t v1; int64_t v2; Packet *q1, *q2; };
static Task *tasktab[11];
static Task *tasklist, *tcb;
static int64_t taskid, v1, v2, qpktcount, holdcount;
static Packet *q1, *q2;

static void createtask(int64_t id, int64_t pri, Packet *wkq, int64_t state, TaskFn fn, int64_t a, int64_t b) {
    Task *t = malloc(sizeof(Task));
    tasktab[id] = t;
    t->link = tasklist; t->id = id; t->pri = pri; t->wkq = wkq; t->state = state; t->fn = fn;
    t->v1 = a; t->v2 = b; t->q1 = NULL; t->q2 = NULL;
    tasklist = t;
}
static Packet *pkt(Packet *link, int64_t id, int64_t kind) {
    Packet *p = malloc(sizeof(Packet));
    for (int i = 0; i <= BUFSIZE; i++) p->a2[i] = 0;
    p->link = link; p->id = id; p->kind = kind; p->a1 = 0;
    return p;
}
static void append(Packet *p, Packet **q) {
    p->link = NULL;
    while (*q) q = &(*q)->link;
    *q = p;
}
static Task *findtcb(int64_t id) {
    Task *t = (1 <= id && id <= 10) ? tasktab[id] : NULL;
    if (!t) { printf("bad task id %lld\n", (long long)id); exit(1); }
    return t;
}
static Task *wait_(void) { tcb->state |= WAITBIT; return tcb; }
static Task *holdself(void) { holdcount++; tcb->state |= HOLDBIT; return tcb->link; }
static Task *release(int64_t id) {
    Task *t = findtcb(id);
    t->state &= ~HOLDBIT;
    return t->pri > tcb->pri ? t : tcb;
}
static Task *qpkt(Packet *p) {
    Task *t = findtcb(p->id);
    qpktcount++;
    p->link = NULL; p->id = taskid;
    if (!t->wkq) { t->wkq = p; t->state |= PKTBIT; if (t->pri > tcb->pri) return t; }
    else append(p, &t->wkq);
    return tcb;
}
static Task *idlefn(Packet *p) {
    (void)p;
    if (--v2 == 0) return holdself();
    if ((v1 & 1) == 0) { v1 = (v1 >> 1) & 32767; return release(I_DEVA); }
    v1 = ((v1 >> 1) & 32767) ^ 0xD008;
    return release(I_DEVB);
}
static Task *workfn(Packet *p) {
    if (!p) return wait_();
    v1 = I_HANDLERA + I_HANDLERB - v1;
    p->id = v1; p->a1 = 0;
    for (int i = 0; i <= BUFSIZE; i++) { v2++; if (v2 > 26) v2 = 1; p->a2[i] = v2; }
    return qpkt(p);
}
static Task *handlerfn(Packet *p) {
    if (p) append(p, p->kind == K_WORK ? &q1 : &q2);
    if (q1) {
        Packet *w = q1;
        int64_t count = w->a1;
        if (count > BUFSIZE) { q1 = q1->link; return qpkt(w); }
        if (q2) {
            Packet *d = q2;
            q2 = q2->link;
            d->a1 = w->a2[count];
            w->a1 = count + 1;
            return qpkt(d);
        }
    }
    return wait_();
}
static Task *devfn(Packet *p) {
    if (!p) {
        if (!q1) return wait_();
        p = q1; q1 = NULL;
        return qpkt(p);
    }
    q1 = p;
    return holdself();
}
static void schedule(void) {
    while (tcb) {
        Packet *p = NULL;
        switch (tcb->state) {
        case S_WAITPKT:
            p = tcb->wkq; tcb->wkq = p->link; p->link = NULL;
            tcb->state = tcb->wkq ? S_RUNPKT : S_RUN;
            /* fall through */
        case S_RUN: case S_RUNPKT: {
            taskid = tcb->id; v1 = tcb->v1; v2 = tcb->v2; q1 = tcb->q1; q2 = tcb->q2;
            Task *t = tcb, *next = tcb->fn(p);
            t->v1 = v1; t->v2 = v2; t->q1 = q1; t->q2 = q2;
            tcb = next;
            break;
        }
        case S_WAIT: case S_HOLD: case 5: case 6: case 7:
            tcb = tcb->link;
            break;
        default:
            return;
        }
    }
}
static void free_packets(Packet *p) { while (p) { Packet *n = p->link; free(p); p = n; } }
static int64_t benchmark(void) {
    tasklist = NULL;
    for (int i = 0; i < 11; i++) tasktab[i] = NULL;
    createtask(I_IDLE, 0, NULL, S_RUN, idlefn, 1, 10000);
    Packet *w = pkt(pkt(NULL, 0, K_WORK), 0, K_WORK);
    createtask(I_WORK, 1000, w, S_WAITPKT, workfn, I_HANDLERA, 0);
    w = pkt(pkt(pkt(NULL, I_DEVA, K_DEV), I_DEVA, K_DEV), I_DEVA, K_DEV);
    createtask(I_HANDLERA, 2000, w, S_WAITPKT, handlerfn, 0, 0);
    w = pkt(pkt(pkt(NULL, I_DEVB, K_DEV), I_DEVB, K_DEV), I_DEVB, K_DEV);
    createtask(I_HANDLERB, 3000, w, S_WAITPKT, handlerfn, 0, 0);
    createtask(I_DEVA, 4000, NULL, S_WAIT, devfn, 0, 0);
    createtask(I_DEVB, 5000, NULL, S_WAIT, devfn, 0, 0);
    tcb = tasklist; qpktcount = 0; holdcount = 0;
    schedule();
    int64_t r = qpktcount * 100000 + holdcount;
    for (Task *t = tasklist; t;) { Task *n = t->link; free_packets(t->wkq); free_packets(t->q1); free_packets(t->q2); free(t); t = n; }
    return r;
}
int main(int argc, char **argv) {
    int64_t n = iterations(argc, argv), r = 0;
    for (int64_t i = 0; i < n; i++) { r = benchmark(); if (r != 2324609297LL) { printf("wrong: %lld\n", (long long)r); return 0; } }
    printf("%lld\n", (long long)r);
}
