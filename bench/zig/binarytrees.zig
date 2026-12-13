const std = @import("std");
// A node without children stands for Node(Leaf, Leaf), as in the C, C++ and Rust versions.
const Node = struct { l: ?*Node, r: ?*Node };
fn make(gpa: std.mem.Allocator, d: u32) !*Node {
    const n = try gpa.create(Node);
    n.* = if (d == 0) .{ .l = null, .r = null } else .{ .l = try make(gpa, d - 1), .r = try make(gpa, d - 1) };
    return n;
}
fn check(t: *const Node) i64 {
    return if (t.l) |l| 1 + check(l) + check(t.r.?) else 1;
}
fn drop(gpa: std.mem.Allocator, t: *Node) void {
    if (t.l) |l| {
        drop(gpa, l);
        drop(gpa, t.r.?);
    }
    gpa.destroy(t);
}
pub fn main(init: std.process.Init) !void {
    const gpa = std.heap.c_allocator;
    const out = std.Io.File.stdout();
    var buf: [128]u8 = undefined;
    const max_depth: u32 = 18;
    const s = try make(gpa, max_depth + 1);
    try out.writeStreamingAll(init.io, try std.fmt.bufPrint(&buf, "stretch {d}\n", .{check(s)}));
    drop(gpa, s);
    const long_lived = try make(gpa, max_depth);
    var d: u32 = 4;
    while (d <= max_depth) : (d += 2) {
        const iters = @as(i64, 1) << @intCast(max_depth - d + 4);
        var total: i64 = 0;
        var i: i64 = 0;
        while (i < iters) : (i += 1) {
            const t = try make(gpa, d);
            total += check(t);
            drop(gpa, t);
        }
        try out.writeStreamingAll(init.io, try std.fmt.bufPrint(&buf, "{d} trees of depth {d} check {d}\n", .{ iters, d, total }));
    }
    try out.writeStreamingAll(init.io, try std.fmt.bufPrint(&buf, "long lived {d}\n", .{check(long_lived)}));
    drop(gpa, long_lived);
}
