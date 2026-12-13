const std = @import("std");
const Body = struct { x: f64, y: f64, z: f64, vx: f64, vy: f64, vz: f64, mass: f64 };
fn energy(b: []const Body) f64 {
    var e: f64 = 0.0;
    for (b, 0..) |p, i| {
        e += 0.5 * p.mass * (p.vx * p.vx + p.vy * p.vy + p.vz * p.vz);
        for (b[i + 1 ..]) |q| {
            const dx = p.x - q.x;
            const dy = p.y - q.y;
            const dz = p.z - q.z;
            e -= p.mass * q.mass / @sqrt(dx * dx + dy * dy + dz * dz);
        }
    }
    return e;
}
fn advance(b: []Body, dt: f64) void {
    for (0..b.len) |i| {
        for (i + 1..b.len) |j| {
            const dx = b[i].x - b[j].x;
            const dy = b[i].y - b[j].y;
            const dz = b[i].z - b[j].z;
            const d2 = dx * dx + dy * dy + dz * dz;
            const mag = dt / (d2 * @sqrt(d2));
            const mi = b[i].mass * mag;
            const mj = b[j].mass * mag;
            b[i].vx -= dx * mj;
            b[i].vy -= dy * mj;
            b[i].vz -= dz * mj;
            b[j].vx += dx * mi;
            b[j].vy += dy * mi;
            b[j].vz += dz * mi;
        }
    }
    for (b) |*p| {
        p.x += dt * p.vx;
        p.y += dt * p.vy;
        p.z += dt * p.vz;
    }
}
pub fn main(init: std.process.Init) !void {
    const pi = 3.141592653589793;
    const solar = 4.0 * pi * pi;
    const dpy = 365.24;
    var b = [_]Body{
        .{ .x = 0, .y = 0, .z = 0, .vx = 0, .vy = 0, .vz = 0, .mass = solar },
        .{ .x = 4.84143144246472090e+00, .y = -1.16032004402742839e+00, .z = -1.03622044471123109e-01, .vx = 1.66007664274403694e-03 * dpy, .vy = 7.69901118419740425e-03 * dpy, .vz = -6.90460016972063023e-05 * dpy, .mass = 9.54791938424326609e-04 * solar },
        .{ .x = 8.34336671824457987e+00, .y = 4.12479856412430479e+00, .z = -4.03523417114321381e-01, .vx = -2.76742510726862411e-03 * dpy, .vy = 4.99852801234917238e-03 * dpy, .vz = 2.30417297573763929e-05 * dpy, .mass = 2.85885980666130812e-04 * solar },
        .{ .x = 1.28943695621391310e+01, .y = -1.51111514016986312e+01, .z = -2.23307578892655734e-01, .vx = 2.96460137564761618e-03 * dpy, .vy = 2.37847173959480950e-03 * dpy, .vz = -2.96589568540237556e-05 * dpy, .mass = 4.36624404335156298e-05 * solar },
        .{ .x = 1.53796971148509165e+01, .y = -2.59193146099879641e+01, .z = 1.79258772950371181e-01, .vx = 2.68067772490389322e-03 * dpy, .vy = 1.62824170038242295e-03 * dpy, .vz = -9.51592254519715870e-05 * dpy, .mass = 5.15138902046611451e-05 * solar },
    };
    var px: f64 = 0;
    var py: f64 = 0;
    var pz: f64 = 0;
    for (b) |p| {
        px += p.vx * p.mass;
        py += p.vy * p.mass;
        pz += p.vz * p.mass;
    }
    b[0].vx = -px / solar;
    b[0].vy = -py / solar;
    b[0].vz = -pz / solar;
    const e0 = energy(&b);
    for (0..5_000_000) |_| advance(&b, 0.01);
    const e1 = energy(&b);
    var buf: [64]u8 = undefined;
    const s = try std.fmt.bufPrint(&buf, "{d} {d}\n", .{ @as(i64, @intFromFloat(@round(e0 * 1e9))), @as(i64, @intFromFloat(@round(e1 * 1e9))) });
    try std.Io.File.stdout().writeStreamingAll(init.io, s);
}
