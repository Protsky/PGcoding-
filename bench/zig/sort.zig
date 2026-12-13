const std = @import("std");
pub fn main(init: std.process.Init) !void {
    const n: usize = 3_000_000;
    var xs: std.ArrayList(i64) = .empty;
    defer xs.deinit(init.gpa);
    var seed: i64 = 7;
    for (0..n) |_| {
        seed = @mod(seed * 1103515245 + 12345, 2147483648);
        try xs.append(init.gpa, seed);
    }
    std.mem.sort(i64, xs.items, {}, std.sort.asc(i64));
    var check: i64 = 0;
    var i: usize = 0;
    while (i < n) : (i += 1000) check = @mod(check + xs.items[i], 1000000007);
    var buf: [64]u8 = undefined;
    try std.Io.File.stdout().writeStreamingAll(init.io, try std.fmt.bufPrint(&buf, "{d} {d} {d}\n", .{ xs.items[0], xs.items[n - 1], check }));
}
