// AWFY Richards in idiomatic Rust: the six tasks live in a `Vec<Task>` (an arena) and
// refer to each other by index (`Option<TaskId>` for the priority-ordered link); packets
// are plain values moved between `VecDeque` queues. Each task's private state is an enum
// variant, so the scheduler dispatches with a `match` on it.
use std::collections::VecDeque;

type TaskId = usize;

const IDLE: TaskId = 0;
const WORK: TaskId = 1;
const HANDLER_A: TaskId = 2;
const HANDLER_B: TaskId = 3;
const DEVICE_A: TaskId = 4;
const DEVICE_B: TaskId = 5;

const BUFSIZE: usize = 3;

const PKTBIT: u32 = 1;
const WAITBIT: u32 = 2;
const HOLDBIT: u32 = 4;

const S_RUN: u32 = 0;
const S_RUNPKT: u32 = 1;
const S_WAIT: u32 = 2;
const S_WAITPKT: u32 = 3;

#[derive(Clone, Copy, PartialEq)]
enum PacketKind {
    Device,
    Work,
}

struct Packet {
    id: TaskId,
    kind: PacketKind,
    a1: usize,
    a2: [i64; BUFSIZE + 1],
}

impl Packet {
    fn new(id: TaskId, kind: PacketKind) -> Packet {
        Packet { id, kind, a1: 0, a2: [0; BUFSIZE + 1] }
    }
}

enum TaskData {
    Idle { v1: i64, count: i64 },
    Work { dest: TaskId, count: i64 },
    Handler { work: VecDeque<Packet>, dev: VecDeque<Packet> },
    Device { pending: Option<Packet> },
}

struct Task {
    pri: i64,
    link: Option<TaskId>,
    wkq: VecDeque<Packet>,
    state: u32,
    data: TaskData,
}

impl Task {
    fn new(pri: i64, link: Option<TaskId>, wkq: Vec<Packet>, state: u32, data: TaskData) -> Task {
        Task { pri, link, wkq: wkq.into(), state, data }
    }
}

struct Scheduler {
    tasks: Vec<Task>,
    cur: TaskId,
    qpkts: i64,
    holds: i64,
}

impl Scheduler {
    fn wait(&mut self) -> Option<TaskId> {
        self.tasks[self.cur].state |= WAITBIT;
        Some(self.cur)
    }

    fn hold_self(&mut self) -> Option<TaskId> {
        self.holds += 1;
        let t = &mut self.tasks[self.cur];
        t.state |= HOLDBIT;
        t.link
    }

    fn release(&mut self, id: TaskId) -> Option<TaskId> {
        self.tasks[id].state &= !HOLDBIT;
        if self.tasks[id].pri > self.tasks[self.cur].pri { Some(id) } else { Some(self.cur) }
    }

    fn queue_packet(&mut self, mut p: Packet) -> Option<TaskId> {
        let t = p.id;
        if t >= self.tasks.len() {
            panic!("bad task id {}", t);
        }
        self.qpkts += 1;
        p.id = self.cur;
        let cur_pri = self.tasks[self.cur].pri;
        let task = &mut self.tasks[t];
        let was_empty = task.wkq.is_empty();
        task.wkq.push_back(p);
        if was_empty {
            task.state |= PKTBIT;
            if task.pri > cur_pri {
                return Some(t);
            }
        }
        Some(self.cur)
    }

    fn idle_fn(&mut self) -> Option<TaskId> {
        let TaskData::Idle { v1, count } = &mut self.tasks[self.cur].data else { unreachable!() };
        *count -= 1;
        if *count == 0 {
            return self.hold_self();
        }
        if *v1 & 1 == 0 {
            *v1 = (*v1 >> 1) & 32767;
            self.release(DEVICE_A)
        } else {
            *v1 = ((*v1 >> 1) & 32767) ^ 0xD008;
            self.release(DEVICE_B)
        }
    }

    fn work_fn(&mut self, pkt: Option<Packet>) -> Option<TaskId> {
        let Some(mut p) = pkt else { return self.wait() };
        let TaskData::Work { dest, count } = &mut self.tasks[self.cur].data else { unreachable!() };
        *dest = HANDLER_A + HANDLER_B - *dest;
        p.id = *dest;
        p.a1 = 0;
        for slot in p.a2.iter_mut() {
            *count += 1;
            if *count > 26 {
                *count = 1;
            }
            *slot = *count;
        }
        self.queue_packet(p)
    }

    fn handler_fn(&mut self, pkt: Option<Packet>) -> Option<TaskId> {
        let TaskData::Handler { work, dev } = &mut self.tasks[self.cur].data else { unreachable!() };
        if let Some(p) = pkt {
            match p.kind {
                PacketKind::Work => work.push_back(p),
                PacketKind::Device => dev.push_back(p),
            }
        }
        let out = match work.front().map(|w| w.a1) {
            None => None,
            Some(count) if count > BUFSIZE => work.pop_front(),
            Some(count) => dev.pop_front().map(|mut d| {
                let w = work.front_mut().unwrap();
                d.a1 = w.a2[count] as usize;
                w.a1 = count + 1;
                d
            }),
        };
        match out {
            Some(p) => self.queue_packet(p),
            None => self.wait(),
        }
    }

    fn device_fn(&mut self, pkt: Option<Packet>) -> Option<TaskId> {
        let TaskData::Device { pending } = &mut self.tasks[self.cur].data else { unreachable!() };
        match pkt {
            None => match pending.take() {
                Some(p) => self.queue_packet(p),
                None => self.wait(),
            },
            Some(p) => {
                *pending = Some(p);
                self.hold_self()
            }
        }
    }

    fn schedule(&mut self) {
        let mut next = Some(self.cur);
        while let Some(t) = next {
            self.cur = t;
            let task = &mut self.tasks[t];
            next = match task.state {
                S_WAITPKT | S_RUN | S_RUNPKT => {
                    let mut pkt = None;
                    if task.state == S_WAITPKT {
                        pkt = task.wkq.pop_front();
                        task.state = if task.wkq.is_empty() { S_RUN } else { S_RUNPKT };
                    }
                    match task.data {
                        TaskData::Idle { .. } => self.idle_fn(),
                        TaskData::Work { .. } => self.work_fn(pkt),
                        TaskData::Handler { .. } => self.handler_fn(pkt),
                        TaskData::Device { .. } => self.device_fn(pkt),
                    }
                }
                0..=7 => task.link,
                _ => return,
            };
        }
    }
}

fn benchmark() -> i64 {
    use PacketKind::{Device, Work};
    let devs = |id| vec![Packet::new(id, Device), Packet::new(id, Device), Packet::new(id, Device)];
    // `link` is the next task in priority order, highest first: DeviceB, DeviceA, ..., Idle
    let tasks = vec![
        Task::new(0, None, vec![], S_RUN, TaskData::Idle { v1: 1, count: 10000 }),
        Task::new(1000, Some(IDLE), vec![Packet::new(IDLE, Work), Packet::new(IDLE, Work)], S_WAITPKT,
                  TaskData::Work { dest: HANDLER_A, count: 0 }),
        Task::new(2000, Some(WORK), devs(DEVICE_A), S_WAITPKT,
                  TaskData::Handler { work: VecDeque::new(), dev: VecDeque::new() }),
        Task::new(3000, Some(HANDLER_A), devs(DEVICE_B), S_WAITPKT,
                  TaskData::Handler { work: VecDeque::new(), dev: VecDeque::new() }),
        Task::new(4000, Some(HANDLER_B), vec![], S_WAIT, TaskData::Device { pending: None }),
        Task::new(5000, Some(DEVICE_A), vec![], S_WAIT, TaskData::Device { pending: None }),
    ];
    let mut s = Scheduler { tasks, cur: DEVICE_B, qpkts: 0, holds: 0 };
    s.schedule();
    s.qpkts * 100000 + s.holds
}

fn main() {
    let iters: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut r = 0;
    for _ in 0..iters {
        r = benchmark();
        if r != 2324609297 {
            println!("wrong: {}", r);
            return;
        }
    }
    println!("{}", r);
}
