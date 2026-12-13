const std = @import("std");
pub fn main(init: std.process.Init) !void {
    const n: i64 = 4000;
    const nf: f64 = @floatFromInt(n);
    var inside: i64 = 0;
    var y: i64 = 0;
    while (y < n) : (y += 1) {
        const ci = 2.0 * @as(f64, @floatFromInt(y)) / nf - 1.0;
        var x: i64 = 0;
        while (x < n) : (x += 1) {
            const cr = 2.0 * @as(f64, @floatFromInt(x)) / nf - 1.5;
            var zr: f64 = 0;
            var zi: f64 = 0;
            var i: i32 = 0;
            var escaped = false;
            while (i < 50 and !escaped) : (i += 1) {
                const tr = zr * zr - zi * zi + cr;
                zi = 2.0 * zr * zi + ci;
                zr = tr;
                if (zr * zr + zi * zi > 4.0) escaped = true;
            }
            if (!escaped) inside += 1;
        }
    }
    var buf: [64]u8 = undefined;
    try std.Io.File.stdout().writeStreamingAll(init.io, try std.fmt.bufPrint(&buf, "{d}\n", .{inside}));
}
