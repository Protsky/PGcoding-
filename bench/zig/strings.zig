const std = @import("std");
pub fn main(init: std.process.Init) !void {
    const gpa = init.gpa;
    const n: i64 = 300_000;
    var text: std.ArrayList(u8) = .empty;
    defer text.deinit(gpa);
    var line: [96]u8 = undefined;
    var i: i64 = 0;
    while (i < n) : (i += 1) {
        try text.appendSlice(gpa, try std.fmt.bufPrint(&line, "item{d},{d},name_{d}\n", .{ i, @mod(i * 7, 1000), @mod(i, 97) }));
    }
    var total: i64 = 0;
    var long_names: i64 = 0;
    var lines = std.mem.splitScalar(u8, text.items, '\n');
    while (lines.next()) |l| {
        if (l.len == 0) continue;
        var f = std.mem.splitScalar(u8, l, ',');
        _ = f.next();
        total += std.fmt.parseInt(i64, f.next().?, 10) catch 0;
        if (f.next().?.len > 6) long_names += 1;
    }
    var buf: [64]u8 = undefined;
    try std.Io.File.stdout().writeStreamingAll(init.io, try std.fmt.bufPrint(&buf, "{d} {d} {d}\n", .{ text.items.len, total, long_names }));
}
