const std = @import("std");
pub fn main(init: std.process.Init) !void {
    // 5M elements with no arguments: an input the compiler cannot see
    var it = init.minimal.args.iterate();
    var n: usize = 5_000_000 - 1;
    while (it.next()) |_| n += 1;
    const xs = try init.gpa.alloc(i64, n);
    defer init.gpa.free(xs);
    for (xs, 0..) |*x, i| x.* = @intCast(i);
    var total: i64 = 0;
    var r: i64 = 0;
    while (r < 10) : (r += 1) {
        var acc: i64 = 0;
        for (xs) |x| {
            const y = x * 3 + r;
            if (@mod(y, 2) == 0) acc += y;
        }
        total += acc;
    }
    var buf: [64]u8 = undefined;
    try std.Io.File.stdout().writeStreamingAll(init.io, try std.fmt.bufPrint(&buf, "{d}\n", .{total}));
}
