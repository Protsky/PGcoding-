const std = @import("std");
pub fn main(init: std.process.Init) !void {
    const n: i64 = 1_000_000;
    var m = std.AutoHashMap(i64, i64).init(init.gpa);
    defer m.deinit();
    var seed: i64 = 42;
    var i: i64 = 0;
    while (i < n) : (i += 1) {
        seed = @mod(seed * 1103515245 + 12345, 2147483648);
        try m.put(@mod(seed, n * 2), i);
    }
    var hits: i64 = 0;
    var sum: i64 = 0;
    i = 0;
    while (i < n * 2) : (i += 1) {
        if (m.get(i)) |v| {
            hits += 1;
            sum += @mod(v, 1000);
        }
    }
    var buf: [64]u8 = undefined;
    try std.Io.File.stdout().writeStreamingAll(init.io, try std.fmt.bufPrint(&buf, "{d} {d} {d}\n", .{ m.count(), hits, sum }));
}
