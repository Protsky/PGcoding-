const std = @import("std");
fn a(i: usize, j: usize) f64 {
    return 1.0 / @as(f64, @floatFromInt((i + j) * (i + j + 1) / 2 + i + 1));
}
fn mulAv(v: []const f64, out: []f64) void {
    for (out, 0..) |*o, i| {
        var s: f64 = 0;
        for (v, 0..) |x, j| s += a(i, j) * x;
        o.* = s;
    }
}
fn mulAtv(v: []const f64, out: []f64) void {
    for (out, 0..) |*o, i| {
        var s: f64 = 0;
        for (v, 0..) |x, j| s += a(j, i) * x;
        o.* = s;
    }
}
pub fn main(init: std.process.Init) !void {
    const n = 3000;
    const u = try init.gpa.alloc(f64, n);
    const v = try init.gpa.alloc(f64, n);
    const t = try init.gpa.alloc(f64, n);
    @memset(u, 1.0);
    for (0..10) |_| {
        mulAv(u, t);
        mulAtv(t, v);
        mulAv(v, t);
        mulAtv(t, u);
    }
    var vbv: f64 = 0;
    var vv: f64 = 0;
    for (u, v) |x, y| {
        vbv += x * y;
        vv += y * y;
    }
    var buf: [64]u8 = undefined;
    const r: i64 = @intFromFloat(@round(@sqrt(vbv / vv) * 1e9));
    try std.Io.File.stdout().writeStreamingAll(init.io, try std.fmt.bufPrint(&buf, "{d}\n", .{r}));
}
