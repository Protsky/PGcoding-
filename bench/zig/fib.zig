const std = @import("std");
fn fib(n: i64) i64 {
    return if (n < 2) n else fib(n - 1) + fib(n - 2);
}
pub fn main(init: std.process.Init) !void {
    // 35 with no arguments: an input the compiler cannot see
    var it = init.minimal.args.iterate();
    var n: i64 = 34;
    while (it.next()) |_| n += 1;
    var buf: [64]u8 = undefined;
    try std.Io.File.stdout().writeStreamingAll(init.io, try std.fmt.bufPrint(&buf, "{d}\n", .{fib(n)}));
}
