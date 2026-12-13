const std = @import("std");
pub fn main(init: std.process.Init) !void {
    const n = 10;
    var perm1: [n]usize = undefined;
    var perm: [n]usize = undefined;
    var count: [n]usize = undefined;
    for (&perm1, 0..) |*p, i| p.* = i;
    var max_flips: i64 = 0;
    var checksum: i64 = 0;
    var sign: i64 = 1;
    var r: usize = n;
    while (true) {
        while (r != 1) : (r -= 1) count[r - 1] = r;
        perm = perm1;
        var flips: i64 = 0;
        var k = perm[0];
        while (k != 0) : (k = perm[0]) {
            std.mem.reverse(usize, perm[0 .. k + 1]);
            flips += 1;
        }
        max_flips = @max(max_flips, flips);
        checksum += sign * flips;
        sign = -sign;
        while (true) {
            if (r == n) {
                var buf: [64]u8 = undefined;
                try std.Io.File.stdout().writeStreamingAll(init.io, try std.fmt.bufPrint(&buf, "{d} {d}\n", .{ checksum, max_flips }));
                return;
            }
            std.mem.rotate(usize, perm1[0 .. r + 1], 1);
            count[r] -= 1;
            if (count[r] > 0) break;
            r += 1;
        }
    }
}
